//! SSH from the box, only to listed machines, without the keys.
//!
//! The keys stay in an `ssh-agent` outside the box, which only signs. Each is tied to its machines (by their host keys)
//! and to one user there, so it is no use for any other machine, nor from one machine to the next. The agent asks this
//! program before each use, and that waits for a person's code. The agent ends with the box.

use std::collections::BTreeMap;
use std::fs::{self, DirBuilder};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use nix::sys::signal::{Signal, kill};
use nix::unistd::{Pid, UnlinkatFlags, unlinkat};

use crate::daemon::{self, Answer, Is, Message};
use crate::rules::Machine;

/// Where the box sees it.
pub const FOLDER: &str = "/run/ai-sudo-ssh";
/// Read by every ssh in the box, so git, scp and rsync work too. The person's own settings are not in there.
pub const SETTINGS: &str = "/etc/ssh/ssh_config";
const READY: &str = "AI_SUDO_SSH";
const CONFIRM: &str = "AI_SUDO_CONFIRM";
/// Servers wait 2 minutes for a login.
const PATIENCE: Duration = Duration::from_secs(110);

/// What was made for one box. Gone when it is dropped.
pub struct Keys {
    pub folder: PathBuf,
    /// The folder and the one around it, held open: once the box is made, their paths lead nowhere here.
    held: (fs::File, fs::File),
    files: Vec<String>,
}

impl Keys {
    fn of(folder: PathBuf, machines: &[Machine]) -> Result<Self, String> {
        let open = |path: &Path| fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()));
        let around = open(folder.parent().unwrap_or(&folder))?;
        let files = ["agent", "config", "known_hosts"].map(str::to_owned).into_iter();
        let files = files.chain(machines.iter().map(|m| format!("{}.pub", m.name))).collect();
        Ok(Self { held: (open(&folder)?, around), folder, files })
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        let agent = std::env::var("SSH_AGENT_PID").ok().and_then(|pid| pid.parse().ok());
        if let Some(agent) = agent.filter(|pid| *pid > 1) {
            let _ = kill(Pid::from_raw(agent), Signal::SIGTERM);
        }
        for file in &self.files {
            let _ = unlinkat(&self.held.0, file.as_str(), UnlinkatFlags::NoRemoveDir);
        }
        if let Some(name) = self.folder.file_name() {
            let _ = unlinkat(&self.held.1, name, UnlinkatFlags::RemoveDir);
        }
    }
}

fn output(command: &mut Command) -> Result<String, String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let done = command.output().map_err(|e| format!("{program}: {e}"))?;
    if done.status.success() {
        return Ok(String::from_utf8_lossy(&done.stdout).into_owned());
    }
    let why = String::from_utf8_lossy(&done.stderr).into_owned();
    Err(format!("{program}: {}", why.lines().find(|line| !line.trim().is_empty()).unwrap_or("it failed")))
}

fn key(machine: &Machine, home: &Path) -> PathBuf {
    machine.key.strip_prefix("~/").map_or_else(|| PathBuf::from(&machine.key), |rest| home.join(rest))
}

/// The machine's own keys, as the person has seen and trusted them before.
fn host_keys(machine: &Machine, home: &Path) -> Result<String, String> {
    let name = if machine.port == 22 {
        machine.host.clone()
    } else {
        format!("[{}]:{}", machine.host, machine.port)
    };
    let mut known = String::new();
    for file in [home.join(".ssh/known_hosts"), PathBuf::from("/etc/ssh/ssh_known_hosts")] {
        let found = Command::new("ssh-keygen").args(["-F", &name, "-f"]).arg(file).output();
        let found = found.map_err(|e| format!("ssh-keygen: {e}"))?;
        for line in String::from_utf8_lossy(&found.stdout).lines() {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if let [names, kind, key, ..] = fields[..]
                && !names.starts_with(['#', '@'])
            {
                known.push_str(&format!("{} {kind} {key}\n", machine.name));
            }
        }
    }
    if known.is_empty() {
        return Err(format!(
            "connect to it once yourself, outside the box: ssh -p {} {}@{}",
            machine.port, machine.user, machine.host
        ));
    }
    Ok(known)
}

/// The fingerprint of a key: two files can hold the same one.
fn fingerprint(machine: &Machine, home: &Path) -> Result<String, String> {
    let print = output(Command::new("ssh-keygen").arg("-lf").arg(key(machine, home)))?;
    print.split(' ').nth(1).map(str::to_owned).ok_or_else(|| "ssh-keygen: no fingerprint".to_owned())
}

/// First time: starts the agent, which starts this program again, with the keys ready to be added.
pub fn prepare(machines: &[Machine], home: &Path, visible: &[PathBuf]) -> Result<Option<Keys>, String> {
    if machines.is_empty() {
        return Ok(None);
    }
    if !Path::new(SETTINGS).is_file() {
        eprintln!("note: ssh is left out: {SETTINGS} is missing. Is OpenSSH installed?");
        return Ok(None);
    }
    if let Some(folder) = std::env::var_os(READY) {
        let keys = Keys::of(PathBuf::from(folder), machines)?;
        add(machines, home, visible, &keys.folder)?;
        return Ok(Some(keys));
    }
    let base = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|path| path.is_dir());
    let now = std::time::SystemTime::UNIX_EPOCH.elapsed().map_err(|e| e.to_string())?.as_nanos();
    let folder = base.unwrap_or_else(|| PathBuf::from("/tmp")).join(format!("ai-sudo-ssh-{now}"));
    DirBuilder::new().mode(0o700).create(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut names: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for machine in machines {
        // `add` says what is wrong with a key that can't be read.
        if let Ok(print) = fingerprint(machine, home) {
            names.entry(print).or_default().push(&machine.name);
        }
    }
    let names: Vec<String> =
        names.iter().map(|(print, names)| format!("{print}={}", names.join(","))).collect();
    let problem = Command::new("ssh-agent")
        // No plug-ins: what is in the box may talk to the agent.
        .args(["-P", "/none", "-a"])
        .arg(folder.join("agent"))
        .arg(&program)
        .args(std::env::args_os().skip(1))
        .env(READY, &folder)
        .env(CONFIRM, names.join(";"))
        .env("SSH_ASKPASS", &program)
        .env("SSH_ASKPASS_REQUIRE", "force")
        .exec();
    let _ = fs::remove_dir_all(&folder);
    Err(format!("ssh-agent: {problem}"))
}

/// One key with all its machines: adding it again for the next one would replace the first.
struct Shared<'a> {
    path: PathBuf,
    machines: Vec<&'a Machine>,
}

fn add(machines: &[Machine], home: &Path, visible: &[PathBuf], folder: &Path) -> Result<(), String> {
    let mut settings = String::from("# Made by ai-sudo: only these machines.\n");
    let mut known = String::new();
    let mut by_key: BTreeMap<String, Shared> = BTreeMap::new();
    let system = [PathBuf::from("/etc"), PathBuf::from("/usr")];
    for machine in machines {
        let ready = || -> Result<(String, PathBuf, String), String> {
            let path = key(machine, home).canonicalize().map_err(|e| format!("{}: {e}", machine.key))?;
            if visible.iter().chain(&system).any(|part| path.starts_with(part)) {
                return Err(format!("{} is in a folder that the box shows", machine.key));
            }
            Ok((fingerprint(machine, home)?, path, host_keys(machine, home)?))
        };
        match ready() {
            Ok((print, path, keys)) => {
                known.push_str(&keys);
                by_key.entry(print).or_insert(Shared { path, machines: vec![] }).machines.push(machine);
            }
            Err(why) => eprintln!("note: ssh {} is left out: {why}", machine.name),
        }
    }
    let write = |name: &str, text: &str| {
        fs::write(folder.join(name), text).map_err(|e| format!("{}: {e}", folder.display()))
    };
    write("known_hosts", &known)?;
    for Shared { path, machines } in by_key.values() {
        let mut command = Command::new("ssh-add");
        command.args(["-q", "-c", "-H"]).arg(folder.join("known_hosts"));
        for machine in machines {
            command.args(["-h", &format!("{}@{}", machine.user, machine.name)]);
        }
        // A key with a password asks for it here, in the terminal.
        command.arg(path).env_remove("SSH_ASKPASS").env_remove("SSH_ASKPASS_REQUIRE");
        if let Err(why) = output(&mut command) {
            let names = machines.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join(", ");
            eprintln!("note: ssh {names} is left out: {why} (it needs OpenSSH 8.9 or newer)");
            continue;
        }
        // The newest is the last one. With it, ssh offers the right key at once.
        let all = output(Command::new("ssh-add").arg("-L"))?;
        let public = all.lines().last().ok_or("ssh-add: no key")?;
        for machine in machines {
            let name = &machine.name;
            write(&format!("{name}.pub"), &format!("{public}\n"))?;
            settings.push_str(&format!(
                "Host {name}\n  HostName {}\n  Port {}\n  User {}\n  HostKeyAlias {name}\n  \
                 IdentityFile {FOLDER}/{name}.pub\n  IdentitiesOnly yes\n",
                machine.host, machine.port, machine.user
            ));
        }
    }
    settings.push_str(&format!(
        "Host *\n  IdentityAgent {FOLDER}/agent\n  UserKnownHostsFile {FOLDER}/known_hosts\n  UpdateHostKeys no\n  \
         StrictHostKeyChecking yes\n  ForwardAgent no\n  PasswordAuthentication no\n"
    ));
    write("config", &settings)
}

/// The agent asks: may this key be used now? `None` when this program was started for something else.
pub fn confirm(arguments: &[&str]) -> Option<Result<(), String>> {
    let names = std::env::var(CONFIRM).ok()?;
    let [question] = arguments else { return None };
    let mut words = question.split_whitespace().map(|w| w.trim_end_matches(['.', '?', ',']));
    let print = words.rfind(|word| word.starts_with("SHA256:"))?;
    let names = names.split(';').filter_map(|part| part.split_once('=')).find(|(key, _)| *key == print);
    Some(names.ok_or_else(|| "an unknown key".to_owned()).and_then(|(_, names)| wait_for_code(names)))
}

fn wait_for_code(names: &str) -> Result<(), String> {
    let names = names.split(',').map(str::to_owned).collect();
    let request = match crate::call(daemon::ASK, &Message::Ssh { names })? {
        Answer::Open => return Ok(()),
        Answer::Asked(request) => request,
        _ => return Err("a strange answer".into()),
    };
    let end = Instant::now() + PATIENCE;
    while Instant::now() < end {
        thread::sleep(Duration::from_millis(500));
        let Answer::List(all) = crate::call(daemon::ASK, &Message::List)? else { break };
        match all.into_iter().find(|r| r.id == request.id).map(|r| r.is) {
            Some(Is::Ok) => return Ok(()),
            Some(Is::Waiting) => {}
            _ => break,
        }
    }
    Err("nobody approved it".into())
}
