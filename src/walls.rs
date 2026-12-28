//! `ai-sudo claude`, or `ai-sudo box COMMAND`: runs a command as you, but without what you can do.
//!
//! It sees a new, almost empty machine: the system read-only, the folders in the rules, and nothing else of yours.
//! No other processes or terminals, no sudo, no keys. Linux itself holds the walls (namespaces); no root is needed.

use std::fs;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::{FileTypeExt, symlink};
use std::os::unix::process::ExitStatusExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use nix::fcntl::{OFlag, open, openat};
use nix::mount::{MntFlags, MsFlags, mount, umount2};
use nix::sched::{CloneFlags, unshare};
use nix::sys::prctl;
use nix::sys::signal::Signal;
use nix::sys::stat::Mode;
use nix::sys::wait::{WaitStatus, wait};
use nix::unistd::{getgid, getuid, pivot_root};
use seccompiler::{
    BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter, SeccompRule,
};
use serde::{Deserialize, Serialize};

use crate::rules::Machine;
use crate::{daemon, ssh};

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct Walls {
    /// Folders and files that the command may change. `~` is your home folder.
    pub write: Vec<String>,
    /// What it may only read, also inside a folder from `write`.
    pub read: Vec<String>,
    /// Settings (environment variables) it gets besides the usual harmless ones.
    pub keep_env: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct Plan {
    uid: u32,
    gid: u32,
    home: PathBuf,
    folder: PathBuf,
    /// Where it really is, where the command sees it, and whether it may change it. Outer folders first.
    parts: Vec<(PathBuf, PathBuf, bool)>,
    /// Made for this box, and always read-only: for SSH.
    made: Vec<(PathBuf, PathBuf)>,
    command: Vec<String>,
}

const USUAL_ENV: [&str; 12] = [
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "TERM",
    "COLORTERM",
    "LANG",
    "LC_ALL",
    "TZ",
    "EDITOR",
    "NO_COLOR",
];
const NEVER: [&str; 8] = ["/proc", "/sys", "/dev", "/run", "/etc", "/usr", "/var/run", "/var/lib"];

fn failed<'a, E: std::fmt::Display>(what: &'a str) -> impl Fn(E) -> String + 'a {
    move |e| format!("the box could not be made: {what}: {e}")
}

/// Where a path really leads. A link on the way that lies in a folder the box may change is refused: a command in an
/// earlier box could have put it there, to be shown something else of yours in this one.
fn really(path: &Path, writable: &[PathBuf]) -> Result<PathBuf, String> {
    let mut real = PathBuf::from("/");
    let mut rest: Vec<PathBuf> = path.components().rev().map(|c| PathBuf::from(c.as_os_str())).collect();
    let mut links = 0;
    while let Some(part) = rest.pop() {
        if part == Path::new("..") {
            real.pop();
            continue;
        }
        let next = real.join(&part);
        let Ok(target) = fs::read_link(&next) else {
            real = next;
            continue;
        };
        links += 1;
        if links > 40 {
            return Err("too many links".into());
        }
        if writable.iter().any(|folder| real.starts_with(folder)) {
            return Err(format!("{} is a link in a folder that the box may change", next.display()));
        }
        rest.extend(target.components().rev().map(|c| PathBuf::from(c.as_os_str())));
    }
    Ok(real)
}

fn plan(walls: &Walls, home: &Path, command: &[&str]) -> Result<Plan, String> {
    let whole =
        |text: &str| text.strip_prefix("~/").map_or_else(|| PathBuf::from(text), |rest| home.join(rest));
    let changeable: Vec<PathBuf> =
        walls.write.iter().filter_map(|text| whole(text).canonicalize().ok()).collect();
    let mut parts = Vec::new();
    for (list, writable) in [(&walls.write, true), (&walls.read, false)] {
        for text in list {
            let path = whole(text);
            if !path.is_absolute() || path.components().any(|c| c.as_os_str() == "..") {
                return Err(format!("{text}: write a whole path, or one that starts with ~/"));
            }
            let real = path.canonicalize().map_err(|e| format!("{text}: {e}"))?;
            if really(&path, &changeable).map_err(|why| format!("{text}: {why}"))? != real {
                return Err(format!("{text}: it changed just now"));
            }
            for p in [&path, &real] {
                if home.starts_with(p) || NEVER.iter().any(|never| p.starts_with(never)) {
                    return Err(format!(
                        "{text}: this would open the box. Name the folders inside it that are needed"
                    ));
                }
            }
            parts.push((real, path, writable));
        }
    }
    // Outer ones first; for the same path, read-only last, so that it wins.
    parts.sort_by(|a, b| (&a.1, !a.2).cmp(&(&b.1, !b.2)));
    Ok(Plan {
        uid: getuid().as_raw(),
        gid: getgid().as_raw(),
        home: home.to_owned(),
        folder: std::env::current_dir().map_err(|e| e.to_string())?,
        parts,
        made: Vec::new(),
        command: command.iter().map(|part| (*part).to_owned()).collect(),
    })
}

fn become_user(inside: (u32, u32), outside: (u32, u32)) -> Result<(), String> {
    fs::write("/proc/self/setgroups", "deny").map_err(failed("setgroups"))?;
    fs::write("/proc/self/uid_map", format!("{} {} 1", inside.0, outside.0)).map_err(failed("user"))?;
    fs::write("/proc/self/gid_map", format!("{} {} 1", inside.1, outside.1)).map_err(failed("group"))
}

/// Outside: make the namespaces, and start this program again as the first process in them.
pub fn enter(walls: &Walls, machines: &[Machine], command: &[&str]) -> Result<u8, String> {
    if getuid().is_root() {
        return Err("start the box as yourself, not as root".into());
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).ok_or("HOME is not set")?;
    let home = home.canonicalize().map_err(|e| format!("HOME: {e}"))?;
    let mut plan = plan(walls, &home, command)?;
    let visible: Vec<PathBuf> = plan.parts.iter().map(|part| part.0.clone()).collect();
    let keys = ssh::prepare(machines, &home, &visible)?;
    if let Some(keys) = &keys {
        plan.made.push((keys.folder.clone(), PathBuf::from(ssh::FOLDER)));
        plan.made.push((keys.folder.join("config"), PathBuf::from(ssh::SETTINGS)));
    }
    let words = serde_json::to_string(&plan).map_err(|e| e.to_string())?;
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let kept: Vec<(String, String)> = std::env::vars()
        .filter(|(name, _)| USUAL_ENV.contains(&name.as_str()) || walls.keep_env.contains(name))
        .collect();

    // Ctrl-C is for the command in the box, which gets it too.
    for signal in [signal_hook::consts::SIGINT, signal_hook::consts::SIGQUIT] {
        signal_hook::flag::register(signal, Arc::new(AtomicBool::new(false))).map_err(|e| e.to_string())?;
    }
    let spaces = CloneFlags::CLONE_NEWUSER
        | CloneFlags::CLONE_NEWNS
        | CloneFlags::CLONE_NEWPID
        | CloneFlags::CLONE_NEWIPC
        | CloneFlags::CLONE_NEWUTS;
    unshare(spaces).map_err(failed("namespaces"))?;
    become_user((0, 0), (plan.uid, plan.gid))?;
    let status = Command::new(program)
        .args(["box-inside", &words])
        .env_clear()
        .envs(kept)
        .env("AI_SUDO_BOX", "1")
        .status()
        .map_err(failed("start"))?;
    Ok(code(status.code(), status.signal()))
}

fn code(exit: Option<i32>, signal: Option<i32>) -> u8 {
    exit.or(signal.map(|s| 128 + s)).and_then(|c| u8::try_from(c).ok()).unwrap_or(1)
}

fn tmpfs(at: &Path, mode: &str) -> Result<(), String> {
    fs::create_dir_all(at).map_err(failed("folder"))?;
    let flags = MsFlags::MS_NOSUID | MsFlags::MS_NODEV;
    mount(Some("tmpfs"), at, Some("tmpfs"), flags, Some(mode)).map_err(failed("tmpfs"))
}

/// Mount points at and below `top`, as this process sees them, each with its switches.
fn mounts_below(top: &Path) -> Result<Vec<(PathBuf, String)>, String> {
    let all = fs::read_to_string("/old/proc/self/mountinfo").map_err(failed("mountinfo"))?;
    let plain = |text: &str| {
        let text = text.replace("\\040", " ").replace("\\011", "\t").replace("\\012", "\n");
        PathBuf::from(text.replace("\\134", "\\"))
    };
    let fields = all.lines().filter_map(|line| {
        let mut fields = line.split(' ').skip(4);
        Some((plain(fields.next()?), fields.next()?.to_owned()))
    });
    Ok(fields.filter(|(point, _)| point.starts_with(top)).collect())
}

/// Opens a path without following any link, and holds on to what is there now.
fn hold(path: &Path) -> Result<OwnedFd, String> {
    let what = path.display().to_string();
    let how = OFlag::O_PATH | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC;
    let mut at = open("/", how, Mode::empty()).map_err(failed(&what))?;
    for part in path.components().filter(|c| matches!(c, Component::Normal(_))) {
        at = openat(&at, part.as_os_str(), how, Mode::empty()).map_err(failed(&what))?;
    }
    Ok(at)
}

/// Shows `real` (of the old machine) at `seen` (of the new one).
fn bind(real: &Path, seen: &Path, writable: bool) -> Result<(), String> {
    let what = seen.display().to_string();
    // Both are taken as they are, without following links that a command in another box may be making just now.
    let held = hold(&Path::new("/old").join(real.strip_prefix("/").unwrap_or(real)))?;
    let from = PathBuf::from(format!("/old/proc/self/fd/{}", held.as_raw_fd()));
    let to = Path::new("/new").join(seen.strip_prefix("/").unwrap_or(seen));
    let there = to.ancestors().find(|part| part.symlink_metadata().is_ok()).unwrap_or(&to);
    if there.canonicalize().map_err(failed(&what))? != there {
        return Err(format!("the box could not be made: {what} leads somewhere else"));
    }
    let kind = fs::metadata(&from).map_err(failed(&what))?;
    if kind.is_dir() {
        fs::create_dir_all(&to).map_err(failed(&what))?;
    } else if !to.exists() {
        fs::create_dir_all(to.parent().unwrap_or(&to)).map_err(failed(&what))?;
        fs::write(&to, "").map_err(failed(&what))?;
    }
    let none = None::<&str>;
    mount(Some(&from), &to, none, MsFlags::MS_BIND | MsFlags::MS_REC, none).map_err(failed(&what))?;
    if kind.file_type().is_char_device() {
        return Ok(());
    }
    // Each mount below has its own switches; those that are on already must stay on.
    for (point, now) in mounts_below(&to)? {
        let on = |switch: &str| now.split(',').any(|s| s == switch);
        let mut flags = MsFlags::MS_BIND | MsFlags::MS_REMOUNT | MsFlags::MS_NOSUID;
        flags.set(MsFlags::MS_RDONLY, !writable || on("ro"));
        flags.set(MsFlags::MS_NODEV, on("nodev"));
        flags.set(MsFlags::MS_NOEXEC, on("noexec"));
        mount(none, &point, none, flags, none).map_err(failed(&what))?;
    }
    Ok(())
}

fn furnish(plan: &Plan) -> Result<(), String> {
    let (new, old) = (Path::new("/new"), Path::new("/old"));
    for part in ["/usr", "/etc"] {
        bind(Path::new(part), Path::new(part), false)?;
    }
    for name in ["bin", "sbin", "lib", "lib64"] {
        match fs::read_link(old.join(name)) {
            Ok(target) => symlink(target, new.join(name)).map_err(failed(name))?,
            Err(_) if old.join(name).is_dir() => {
                let path = Path::new("/").join(name);
                bind(&path, &path, false)?;
            }
            Err(_) => {}
        }
    }
    tmpfs(&new.join("dev"), "mode=0755")?;
    for name in ["null", "zero", "full", "random", "urandom", "tty"] {
        let path = Path::new("/dev").join(name);
        bind(&path, &path, true)?;
    }
    // Terminals of its own: yours can't be opened from in here.
    fs::create_dir(new.join("dev/pts")).map_err(failed("terminals"))?;
    let flags = MsFlags::MS_NOSUID | MsFlags::MS_NOEXEC;
    let words = Some("newinstance,ptmxmode=0666,mode=0620");
    mount(Some("devpts"), &new.join("dev/pts"), Some("devpts"), flags, words).map_err(failed("terminals"))?;
    let links = [
        ("pts/ptmx", "ptmx"),
        ("/proc/self/fd", "fd"),
        ("/proc/self/fd/0", "stdin"),
        ("/proc/self/fd/1", "stdout"),
        ("/proc/self/fd/2", "stderr"),
    ];
    for (target, name) in links {
        symlink(target, new.join("dev").join(name)).map_err(failed(name))?;
    }
    tmpfs(&new.join("dev/shm"), "mode=1777")?;
    tmpfs(&new.join("tmp"), "mode=1777")?;
    tmpfs(&new.join("var/tmp"), "mode=1777")?;
    tmpfs(&new.join("run"), "mode=0755")?;
    fs::create_dir_all(new.join("proc")).map_err(failed("proc"))?;
    let flags = MsFlags::MS_NOSUID | MsFlags::MS_NODEV | MsFlags::MS_NOEXEC;
    mount(Some("proc"), &new.join("proc"), Some("proc"), flags, None::<&str>).map_err(failed("proc"))?;

    // Of the running system only two things: how to find names on the network, and the door for asking.
    if let Ok(target) = fs::read_link(old.join("etc/resolv.conf")) {
        let target = Path::new("/etc").join(target);
        let target: PathBuf = target.components().fold(PathBuf::new(), |mut path, part| {
            if part.as_os_str() == ".." {
                path.pop();
            } else {
                path.push(part);
            }
            path
        });
        // The second one is where Windows keeps it for the Linux inside it (WSL).
        let known = target.starts_with("/run") || target == Path::new("/mnt/wsl/resolv.conf");
        if known && old.join(target.strip_prefix("/").unwrap_or(&target)).exists() {
            bind(&target, &target, false)?;
        }
    }
    let door = Path::new(daemon::ASK_FOLDER);
    if old.join(door.strip_prefix("/").unwrap_or(door)).is_dir() {
        bind(door, door, false)?;
    }
    let home = new.join(plan.home.strip_prefix("/").unwrap_or(&plan.home));
    fs::create_dir_all(home).map_err(failed("home"))?;
    plan.made.iter().try_for_each(|(real, seen)| bind(real, seen, false))?;
    plan.parts.iter().try_for_each(|(real, seen, writable)| bind(real, seen, *writable))
}

/// The terminal is shared with the box. Two old calls would let the command type into it, and so run something as you
/// after it ended. The kernel's key store is shared by all your programs, so that is closed too. And so is the direct
/// line from a virtual machine to the computer around it (vsock): under Windows it can start programs there. io_uring
/// would open that line without asking this filter; programs do without it.
fn forbid_calls() -> Result<(), String> {
    let only = |place: u8, value: u64| {
        SeccompCondition::new(place, SeccompCmpArgLen::Dword, SeccompCmpOp::Eq, value)
            .and_then(|condition| SeccompRule::new(vec![condition]))
            .map_err(failed("calls"))
    };
    // TIOCSTI and TIOCLINUX, the same numbers on x86 and ARM.
    let terminal = vec![only(1, 0x5412)?, only(1, 0x541C)?];
    let calls = [
        (libc::SYS_ioctl, terminal),
        (libc::SYS_socket, vec![only(0, libc::AF_VSOCK.unsigned_abs().into())?]),
        (libc::SYS_io_uring_setup, vec![]),
        (libc::SYS_add_key, vec![]),
        (libc::SYS_keyctl, vec![]),
        (libc::SYS_request_key, vec![]),
    ];
    let machine = std::env::consts::ARCH.try_into().map_err(failed("calls"))?;
    let no = SeccompAction::Errno(libc::EPERM.unsigned_abs());
    let filter = SeccompFilter::new(calls.into_iter().collect(), SeccompAction::Allow, no, machine);
    let program: BpfProgram = filter.and_then(TryInto::try_into).map_err(failed("calls"))?;
    seccompiler::apply_filter(&program).map_err(failed("calls"))
}

/// Inside: the first process. Builds the new machine, gives up every power, starts the command and waits.
pub fn inside(words: &str) -> Result<u8, String> {
    prctl::set_pdeathsig(Signal::SIGKILL).map_err(failed("parent"))?;
    let plan: Plan = serde_json::from_str(words).map_err(|e| e.to_string())?;
    let none = None::<&str>;
    mount(none, "/", none, MsFlags::MS_REC | MsFlags::MS_PRIVATE, none).map_err(failed("private"))?;
    let base = Path::new("/tmp");
    tmpfs(base, "mode=0755")?;
    std::env::set_current_dir(base).map_err(failed("base"))?;
    fs::create_dir("old").map_err(failed("old"))?;
    pivot_root(".", "old").map_err(failed("first turn"))?;
    std::env::set_current_dir("/").map_err(failed("base"))?;
    tmpfs(Path::new("/new"), "mode=0755")?;
    furnish(&plan)?;
    std::env::set_current_dir("/new").map_err(failed("new"))?;
    pivot_root(".", ".").map_err(failed("second turn"))?;
    umount2(".", MntFlags::MNT_DETACH).map_err(failed("leaving the old machine"))?;
    std::env::set_current_dir("/").map_err(failed("new"))?;

    // One more user namespace, and it can't make others: from in there these mounts can't be undone.
    fs::write("/proc/sys/user/max_user_namespaces", "1").map_err(failed("last namespace"))?;
    unshare(CloneFlags::CLONE_NEWUSER).map_err(failed("last namespace"))?;
    become_user((plan.uid, plan.gid), (0, 0))?;
    prctl::set_no_new_privs().map_err(failed("no new powers"))?;
    forbid_calls()?;

    let (program, arguments) = plan.command.split_first().ok_or("say which command to start")?;
    let folder = if plan.folder.is_dir() { &plan.folder } else { &plan.home };
    let child = Command::new(program)
        .args(arguments)
        .current_dir(folder)
        .spawn()
        .map_err(|e| format!("{program}: {e} (is its folder in the rules of the box?)"))?;
    let child = i32::try_from(child.id()).map_err(|e| e.to_string())?;
    loop {
        // Also ends what others left behind. When this process ends, everything in the box does.
        match wait().map_err(|e| e.to_string())? {
            WaitStatus::Exited(pid, exit) if pid.as_raw() == child => return Ok(code(Some(exit), None)),
            WaitStatus::Signaled(pid, by, _) if pid.as_raw() == child => {
                return Ok(code(None, Some(by as i32)));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_that_open_the_box_are_refused() {
        let home = std::env::temp_dir().join(format!("ai-sudo-home-{}", std::process::id()));
        fs::create_dir_all(home.join("work/live")).expect("a folder");
        let home = home.canonicalize().expect("a folder");
        let walls = |write: &str, read: &str| Walls {
            write: vec![write.to_owned()],
            read: vec![read.to_owned()],
            keep_env: vec![],
        };
        let good = plan(&walls("~/work", "~/work/live"), &home, &["x"]).expect("good");
        let seen: Vec<_> = good.parts.iter().map(|p| (p.1.clone(), p.2)).collect();
        assert_eq!(seen, [(home.join("work"), true), (home.join("work/live"), false)]);
        let above = home.parent().expect("a parent").display().to_string();
        symlink("/run", home.join("work/link")).expect("a link");
        for wrong in ["~/", "/", &above, "/run", "/proc/1", "work", "~/work/../..", "~/work/link", "~/none"] {
            assert!(plan(&walls(wrong, "~/work"), &home, &["x"]).is_err(), "{wrong}");
        }
        // A link of one's own on the way is fine, but not where the box could have made it.
        symlink(home.join("work"), home.join("short")).expect("a link");
        assert!(plan(&walls("~/short", "~/short/live"), &home, &["x"]).is_ok());
        fs::write(home.join("password"), "").expect("a file");
        fs::create_dir(home.join("work/sub")).expect("a folder");
        symlink("../../password", home.join("work/sub/live")).expect("a link");
        symlink("sub", home.join("work/other")).expect("a link");
        for wrong in ["~/work/sub/live", "~/short/sub/live", "~/work/other/live", "~/work/other"] {
            let why = plan(&walls("~/work", wrong), &home, &["x"]).err().unwrap_or_default();
            assert!(why.contains("is a link in a folder"), "{wrong}: {why}");
        }
        fs::remove_dir_all(home).expect("removed");
    }
}
