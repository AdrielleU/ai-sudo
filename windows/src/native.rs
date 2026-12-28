//! The lock of Windows itself (Microsoft Execution Containers): the program runs as you, but Windows lets it open only
//! what is listed, sees no other programs or windows, and can't become administrator.

use std::path::{Path, PathBuf};

use crossterm_winapi::{Console, Handle};
use mxc_sdk::v1::policy::{
    FilesystemPolicy, NetworkAction, NetworkEgressPolicy, NetworkIngressPolicy, NetworkPolicy, UiPolicy,
};
use mxc_sdk::v1::{self, ContainerRequest, Containment, SpawnExtendedOptions, SpawnStdio, WaitResult};

use crate::rules::{self, Rules};
use crate::{command, setting};

const USUAL_ENV: [&str; 31] = [
    "PATH",
    "PATHEXT",
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "COMSPEC",
    "USERPROFILE",
    "HOMEDRIVE",
    "HOMEPATH",
    "USERNAME",
    "USERDOMAIN",
    "COMPUTERNAME",
    "LOCALAPPDATA",
    "APPDATA",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "PROGRAMFILES(X86)",
    "PROGRAMW6432",
    "COMMONPROGRAMFILES",
    "COMMONPROGRAMFILES(X86)",
    "COMMONPROGRAMW6432",
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
    "OS",
    "TERM",
    "COLORTERM",
    "NO_COLOR",
    "LANG",
    "TZ",
    "WT_SESSION",
    "PSMODULEPATH",
];

fn request(rules: &Rules, folder: PathBuf, line: String) -> Result<ContainerRequest, String> {
    let home = setting("USERPROFILE")?;
    let (write, read) = rules::folders(&rules.walls, &home, &[folder])?;
    let program = std::env::current_exe().and_then(|p| p.canonicalize()).map_err(|e| e.to_string())?;
    if let Some(part) = write.iter().find(|p| p.canonicalize().is_ok_and(|p| program.starts_with(p))) {
        return Err(format!("{}: ai-sudo itself is in there, and the box could change it", part.display()));
    }
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    let real = here.canonicalize().map_err(|e| e.to_string())?;
    if !write.iter().chain(&read).any(|p| p.canonicalize().is_ok_and(|p| real.starts_with(p))) {
        return Err(format!(
            "{}: this folder is not in your rules. Go to one that is, or add it",
            here.display()
        ));
    }
    let kept = |name: &str| {
        USUAL_ENV.iter().any(|usual| usual.eq_ignore_ascii_case(name))
            || rules.walls.keep_env.iter().any(|keep| keep.eq_ignore_ascii_case(name))
    };
    let mut environment: Vec<(String, String)> = std::env::vars().filter(|(name, _)| kept(name)).collect();
    environment.push(("AI_SUDO_BOX".into(), "1".into()));
    // Git Bash can't start in this lock; without this, Claude Code would try it first.
    environment.push(("CLAUDE_CODE_USE_POWERSHELL_TOOL".into(), "1".into()));
    let words = |paths: Vec<PathBuf>| paths.iter().map(|p| p.display().to_string()).collect();
    let local = if rules.walls.localhost { NetworkAction::Allow } else { NetworkAction::Deny };
    Ok(ContainerRequest {
        containment: Containment::Process,
        filesystem: Some(FilesystemPolicy {
            readwrite_paths: words(write),
            readonly_paths: words(read),
            ..Default::default()
        }),
        network: Some(NetworkPolicy {
            egress: Some(NetworkEgressPolicy { default: Some(NetworkAction::Allow), ..Default::default() }),
            ingress: Some(NetworkIngressPolicy {
                default: Some(NetworkAction::Deny),
                host_loopback: Some(local),
            }),
            ..Default::default()
        }),
        // Most programs need some of the screen's functions to start at all. No clipboard, and no typing for you.
        ui: Some(UiPolicy { disable: false, ..Default::default() }),
        working_directory: Some(here.display().to_string()),
        environment: Some(environment),
        ..ContainerRequest::new(line)
    })
}

/// What was typed into this window but not read yet. A program can put keys there too, and the next one to read them
/// is your PowerShell, outside the box.
fn forget_keys() -> Result<(), String> {
    let Ok(keys) = Handle::input_handle() else {
        return Ok(());
    };
    let console = Console::from(keys);
    // An error means that this is no window: then there are no keys.
    while console.number_of_console_input_events().is_ok_and(|waiting| waiting > 0) {
        console.read_console_input().map_err(|e| format!("this window's keys: {e}. Close it"))?;
    }
    Ok(())
}

pub fn enter(rules: &Rules, folder: PathBuf, arguments: &[String]) -> Result<u8, String> {
    let (name, rest) = arguments.split_first().ok_or("say which program to start")?;
    let path: Vec<PathBuf> = std::env::split_paths(&setting("PATH")?).collect();
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    let program = command::find(name, &path, Path::new(&here))
        .ok_or_else(|| format!("{name} is not installed here, or not in your PATH"))?;
    let request = request(rules, folder, command::line(&program, rest)?)?;
    let mut options = SpawnExtendedOptions::default();
    options.stdio = SpawnStdio::Inherit;
    let mut child = v1::spawn_with_extended_options(request, options).map_err(|e| {
        format!("the box could not be made: {e}. It needs Windows 11, 24H2 or newer, with its updates. See: ai-sudo check")
    })?;
    let end = child.wait();
    drop(child); // with all that it started
    forget_keys()?;
    match end.map_err(|e| e.to_string())? {
        WaitResult::Exited(code) => Ok(u8::try_from(code).unwrap_or(1)),
        WaitResult::TimedOut => Err("it took too long".into()),
    }
}

pub fn check(rules: &Rules, folder: PathBuf) -> Result<u8, String> {
    let home = setting("USERPROFILE")?;
    let (write, read) = rules::folders(&rules.walls, &home, &[folder])?;
    println!("ok: the rules. {} folders to change, {} to read", write.len(), read.len());
    let probe = v1::probe(None).map_err(|e| format!("this Windows can't make the box: {e}"))?;
    println!("ok: this Windows. {probe:?}");
    Ok(0)
}
