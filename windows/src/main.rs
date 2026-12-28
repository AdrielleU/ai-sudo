//! ai-sudo for Windows. Two locks to choose from:
//! native: Windows' own, made by Microsoft for AI programs (MXC); the program sees only the listed folders.
//! wsl: the ai-sudo box in the Linux inside Windows, with the approvals by code.

mod command;
#[cfg(windows)]
mod native;
mod rules;

use std::path::PathBuf;
use std::process::{Command, ExitCode};

use rules::{Lock, Rules};

const HELP: &str = "\
ai-sudo: start an AI in a locked box.

  ai-sudo claude               starts it (or any other program) as you, but it sees only the folders that you listed
  ai-sudo --native claude      with the lock of Windows itself: Windows programs work
  ai-sudo --wsl claude         in the Linux inside Windows (WSL2), with ai-sudo installed there: root commands, SSH and
                               pushes after a code from your authenticator app
  ai-sudo check                are your rules good, and can this Windows do it?
  ai-sudo --version

Without --native or --wsl, 'use' in your rules decides. The first start makes the rules, and says where they are.
In the Linux, and only there: ai-sudo --wsl list, ai-sudo --wsl approve NUMBER.";

fn setting(name: &str) -> Result<PathBuf, String> {
    std::env::var_os(name).map(PathBuf::from).ok_or_else(|| format!("{name} is not set"))
}

/// The rules; the first time, the example is put there and the person fills it in.
fn my_rules() -> Result<(Rules, PathBuf), String> {
    let folder = setting("APPDATA")?.join("ai-sudo");
    let file = folder.join("rules.toml");
    if !file.exists() {
        std::fs::create_dir_all(&folder)
            .and_then(|()| std::fs::write(&file, rules::EXAMPLE))
            .map_err(|e| format!("{}: {e}", file.display()))?;
        return Err(format!(
            "your rules are new. Write in {} which folders the AI may see, then start again",
            file.display()
        ));
    }
    Ok((rules::read(&file)?, folder))
}

/// Everything after `--exec` arrives there as it is; bash is only there to know the PATH of the person.
fn in_linux(rules: &Rules, arguments: &[String]) -> Result<u8, String> {
    let mut start = Command::new(setting("SYSTEMROOT")?.join("System32").join("wsl.exe"));
    if !rules.wsl.distribution.is_empty() {
        start.args(["--distribution", &rules.wsl.distribution]);
    }
    start.args(["--exec", "bash", "-lc", "exec ai-sudo \"$@\"", "ai-sudo"]).args(arguments);
    let end = start.status().map_err(|e| format!("wsl.exe: {e}. Is WSL2 installed? wsl --install"))?;
    Ok(end.code().and_then(|code| u8::try_from(code).ok()).unwrap_or(1))
}

#[cfg(windows)]
fn in_windows(rules: &Rules, folder: PathBuf, arguments: &[String]) -> Result<u8, String> {
    native::enter(rules, folder, arguments)
}

#[cfg(windows)]
fn check(rules: &Rules, folder: PathBuf) -> Result<u8, String> {
    native::check(rules, folder)
}

#[cfg(not(windows))]
fn in_windows(_: &Rules, _: PathBuf, _: &[String]) -> Result<u8, String> {
    Err("this program is for Windows".into())
}

#[cfg(not(windows))]
fn check(_: &Rules, _: PathBuf) -> Result<u8, String> {
    Err("this program is for Windows".into())
}

fn run(arguments: &[String]) -> Result<u8, String> {
    let (asked, rest) = match arguments.first().map(String::as_str) {
        Some("--native") => (Some(Lock::Native), &arguments[1..]),
        Some("--wsl") => (Some(Lock::Wsl), &arguments[1..]),
        _ => (None, arguments),
    };
    match rest.first().map(String::as_str) {
        None | Some("help" | "--help" | "-h") => {
            println!("{HELP}");
            return Ok(0);
        }
        Some("--version") => {
            println!("ai-sudo {}", env!("CARGO_PKG_VERSION"));
            return Ok(0);
        }
        _ => {}
    }
    if std::env::var_os("AI_SUDO_BOX").is_some() {
        return Err("this is a box already".into());
    }
    let (rules, folder) = my_rules()?;
    match asked.unwrap_or(rules.lock) {
        Lock::Wsl => in_linux(&rules, rest),
        Lock::Native => match rest {
            [word] if word == "check" => check(&rules, folder),
            [word, ..]
                if ["list", "approve", "refuse", "ask", "push", "commands", "set-up"]
                    .contains(&word.as_str()) =>
            {
                Err(format!("{word}: approvals by code are only in the Linux: ai-sudo --wsl {word}"))
            }
            _ => in_windows(&rules, folder, rest),
        },
    }
}

fn main() -> ExitCode {
    let arguments: Vec<String> =
        std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    match run(&arguments) {
        Ok(code) => ExitCode::from(code),
        Err(why) => {
            eprintln!("FAILED: {}", why.trim());
            ExitCode::FAILURE
        }
    }
}
