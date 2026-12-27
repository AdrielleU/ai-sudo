//! The part that runs as root. It knows who is talking from the kernel, never from what they say.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt, chown};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use nix::sys::signal::{Signal, killpg};
use nix::sys::socket::{getsockopt, sockopt::PeerCredentials};
use nix::unistd::Pid;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::rules::{self, Command, Machine, Rules};
use crate::users::{self, Person};
use crate::{files, push, totp};

/// Two doors. The box shows only this folder, so what is in the box can ask and can't even see the other door.
pub const ASK_FOLDER: &str = "/run/ai-sudo/ask";
pub const ASK: &str = "/run/ai-sudo/ask/socket";
pub const APPROVE: &str = "/run/ai-sudo/approve/socket";
pub const RULES: &str = "/etc/ai-sudo/rules.toml";
pub const APPROVERS: &str = "/etc/ai-sudo/approvers";
const STATE: &str = "/var/lib/ai-sudo";

const LASTS: Duration = Duration::from_secs(600);
const MOST_WAITING: usize = 10;
const KEPT: usize = 100;
const MOST_TALKING: usize = 8; // for each user and door, so that an AI can't keep its person out
const WRONG_MOST: usize = 5;
const WRONG_WINDOW: Duration = Duration::from_secs(900);
const LONGEST_MESSAGE: usize = 8192;
const OUTPUT_SHOWN: u64 = 8192;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Message {
    Commands,
    Ask {
        command: String,
        values: Vec<String>,
    },
    Push {
        name: String,
        what: Option<String>,
        project: String,
    },
    /// The agent of a box asks whether keys for these machines may be used.
    Ssh {
        names: Vec<String>,
    },
    List,
    /// `shown` is the command the person was looking at.
    Approve {
        id: u64,
        shown: Vec<String>,
        code: String,
    },
    Refuse {
        id: u64,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Commands(Vec<String>),
    Asked(Request),
    List(Vec<Request>),
    Ran { request: Request, output: Option<String> },
    Refused,
    Open,
    Error(String),
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Is {
    Waiting,
    Running,
    Ok,
    Failed(String),
    Refused,
    Expired,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Request {
    pub id: u64,
    pub by: String,
    pub run: Vec<String>,
    /// In words, and for a push what is in it.
    pub title: String,
    pub about: String,
    pub is: Is,
    #[serde(skip)]
    asked: Option<Instant>,
    #[serde(skip)]
    timeout: Duration,
    #[serde(skip)]
    show_output: bool,
    /// Not as root but as this person.
    #[serde(skip)]
    person: Option<Person>,
    /// Runs nothing: opens SSH to these machines.
    #[serde(skip)]
    opens: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Door {
    Ask,
    Approve,
}

#[derive(Default)]
struct State {
    last_id: u64,
    requests: Vec<Request>,
    wrong: BTreeMap<String, Vec<Instant>>,
    talking: BTreeMap<(Door, u32), usize>,
    /// Until when someone's boxes may connect to a machine.
    open: BTreeMap<(String, String), Instant>,
}

struct Daemon {
    rules: Rules,
    names: BTreeMap<u32, String>,
    state: Mutex<State>,
    looking: Mutex<()>, // at one push at a time
}

fn log(event: &str, about: &str) {
    println!("event={event} {about}");
}

fn describe(request: &Request) -> String {
    format!("id={} by={} run={:?}", request.id, request.by, request.run)
}

pub fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The code's time step, once: it is used up on disk before anything happens because of it.
pub fn use_code(secret: &[u8], name: &str, code: &str) -> Result<bool, String> {
    let path = Path::new(STATE).join(format!("{name}.step"));
    let last = match fs::read_to_string(&path) {
        Ok(text) => text.trim().parse().map_err(|_| format!("{} is damaged", path.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    match totp::matching_step(secret, code, unix_now(), last) {
        Some(step) => files::replace(&path, &step.to_string()).map(|()| true),
        None => Ok(false),
    }
}

fn execute(
    name: &str,
    run: &[String],
    timeout: Duration,
    person: Option<&Person>,
) -> Result<(Is, String), String> {
    run.iter().try_for_each(|part| rules::safe_part(part))?;
    execute_unchecked(name, run, timeout, person)
}

fn execute_unchecked(
    name: &str,
    run: &[String],
    timeout: Duration,
    person: Option<&Person>,
) -> Result<(Is, String), String> {
    let path = PathBuf::from(STATE).join(format!("output-{name}"));
    let _ = fs::remove_file(&path);
    let mut output = fs::OpenOptions::new()
        .read(true)
        .append(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let copy = |file: &fs::File| file.try_clone().map(Stdio::from).map_err(|e| e.to_string());
    let (program, arguments) = run.split_first().ok_or("nothing to run")?;
    let mut command = std::process::Command::new(program);
    if let Some(person) = person {
        command.uid(person.uid).gid(person.gid);
    }
    let mut child = command
        .args(arguments)
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .env("HOME", person.map_or("/root", |p| p.home.as_str()))
        .env("LANG", "C.UTF-8")
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(copy(&output)?)
        .stderr(copy(&output)?)
        .process_group(0)
        .spawn()
        .map_err(|e| format!("{program}: {e}"))?;
    let group = Pid::from_raw(i32::try_from(child.id()).map_err(|e| e.to_string())?);
    let end = Instant::now() + timeout;
    let is = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) if status.success() => break Is::Ok,
            Some(status) => break Is::Failed(status.to_string()),
            None if Instant::now() > end => {
                let _ = killpg(group, Signal::SIGKILL);
                let _ = child.wait();
                break Is::Failed(format!("stopped after {} seconds", timeout.as_secs()));
            }
            None => thread::sleep(Duration::from_millis(100)),
        }
    };
    let size = output.metadata().map_or(0, |m| m.len());
    let mut tail = Vec::new();
    let _ = output.seek(SeekFrom::Start(size.saturating_sub(OUTPUT_SHOWN)));
    let _ = output.take(OUTPUT_SHOWN).read_to_end(&mut tail);
    Ok((is, String::from_utf8_lossy(&tail).into_owned()))
}

impl Daemon {
    fn state(&self) -> MutexGuard<'_, State> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        for request in &mut state.requests {
            if request.is == Is::Waiting && request.asked.is_none_or(|asked| asked.elapsed() > LASTS) {
                request.is = Is::Expired;
            }
        }
        state
    }

    fn approves(&self, name: &str) -> bool {
        self.rules.approvers.iter().any(|a| a == name)
    }

    fn machines(&self, names: &[String]) -> Result<Vec<&Machine>, String> {
        let find = |name: &String| self.rules.machines.iter().find(|m| m.name == *name);
        let found: Option<Vec<_>> = names.iter().map(find).collect();
        found.filter(|all| !all.is_empty()).ok_or_else(|| "this machine is not on the list".to_owned())
    }

    fn ssh(&self, name: &str, names: &[String]) -> Result<Answer, String> {
        if !self.rules.askers.iter().any(|a| a == name) {
            return Err("you are not on the askers list".into());
        }
        let machines = self.machines(names)?;
        let list = names.join(", ");
        {
            let state = self.state();
            let open = |m: &&Machine| {
                let until = state.open.get(&(name.to_owned(), m.name.clone()));
                !m.code || until.is_some_and(|until| *until > Instant::now())
            };
            if machines.iter().all(open) {
                log("ssh_used", &format!("by={name} machines={list:?}"));
                return Ok(Answer::Open);
            }
        }
        let about = machines.iter().map(|m| {
            format!("{}: as {} at {} port {}, for {} minutes", m.name, m.user, m.host, m.port, m.minutes)
        });
        let about: Vec<String> = about.collect();
        let request = self.add(Request {
            id: 0,
            by: name.to_owned(),
            run: ["ssh".to_owned()].into_iter().chain(names.iter().cloned()).collect(),
            title: format!("open SSH to {list}"),
            about: format!("{}\n\nThe AI can then do there what that login can.", about.join("\n")),
            is: Is::Waiting,
            asked: Some(Instant::now()),
            timeout: Duration::ZERO,
            show_output: false,
            person: None,
            opens: names.to_vec(),
        })?;
        Ok(Answer::Asked(request))
    }

    fn open(&self, request: &Request) -> Answer {
        let mut state = self.state();
        for machine in self.machines(&request.opens).unwrap_or_default() {
            let until = Instant::now() + Duration::from_secs(machine.minutes * 60);
            state.open.insert((request.by.clone(), machine.name.clone()), until);
        }
        if let Some(kept) = state.requests.iter_mut().find(|r| r.id == request.id) {
            kept.is = Is::Ok;
        }
        log("ssh_opened", &describe(request));
        Answer::Ran { request: Request { is: Is::Ok, ..request.clone() }, output: None }
    }

    fn run(&self, request: &Request, reader_approves: bool) -> Answer {
        if !request.opens.is_empty() {
            return self.open(request);
        }
        log("started", &describe(request));
        let (is, output) =
            execute(&(request.id % 100).to_string(), &request.run, request.timeout, request.person.as_ref())
                .unwrap_or_else(|why| (Is::Failed(why), String::new()));
        log("ended", &format!("{} result={is:?}", describe(request)));
        let mut done = request.clone();
        done.is = is.clone();
        if let Some(kept) = self.state().requests.iter_mut().find(|r| r.id == request.id) {
            kept.is = is;
        }
        let output = (reader_approves || request.show_output).then_some(output);
        Answer::Ran { request: done, output }
    }

    fn ask(&self, name: &str, command: &str, values: &[String]) -> Result<Answer, String> {
        if !self.rules.askers.iter().any(|a| a == name) {
            return Err("you are not on the askers list".into());
        }
        let rule: &Command = self
            .rules
            .commands
            .iter()
            .find(|c| c.name == command)
            .ok_or("there is no such command here. See: ai-sudo commands")?;
        let run = rule.fill(values)?;
        run.iter().try_for_each(|part| rules::safe_part(part))?;
        let request = Request {
            id: 0,
            by: name.to_owned(),
            title: run.join(" "),
            about: String::new(),
            run,
            is: if rule.code { Is::Waiting } else { Is::Running },
            asked: Some(Instant::now()),
            timeout: Duration::from_secs(rule.timeout_seconds),
            show_output: rule.show_output,
            person: None,
            opens: Vec::new(),
        };
        let request = self.add(request)?;
        if rule.code { Ok(Answer::Asked(request)) } else { Ok(self.run(&request, false)) }
    }

    /// Looks what would be pushed, and asks for exactly that.
    fn push(&self, name: &str, push: &str, what: Option<String>, project: &str) -> Result<Answer, String> {
        if !self.rules.askers.iter().any(|a| a == name) {
            return Err("you are not on the askers list".into());
        }
        let rule = self.rules.pushes.iter().find(|p| p.name == push);
        let rule = rule.ok_or("no such project may be pushed here. See: ai-sudo commands")?;
        let what = what.unwrap_or_else(|| rule.branches[0].clone());
        if !rule.allows(&what) {
            return Err(format!("only these may be pushed: {}", rule.branches.join(", ")));
        }
        if !project.starts_with('/') || project.chars().any(char::is_control) {
            return Err("start it in the project's folder".into());
        }
        let person = users::find(name)?;
        let program = std::env::current_exe().map_err(|e| e.to_string())?.display().to_string();
        let words = |parts: &[&str]| parts.iter().map(|p| (*p).to_owned()).collect::<Vec<_>>();
        let _one = self.looking.lock().unwrap_or_else(PoisonError::into_inner);
        let folder = Path::new(push::FOLDER).join(name);
        let make = || -> std::io::Result<()> {
            fs::create_dir_all(&folder)?;
            fs::set_permissions(push::FOLDER, fs::Permissions::from_mode(0o755))?;
            chown(&folder, Some(person.uid), Some(person.gid))?;
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o700))
        };
        make().map_err(|e| format!("{}: {e}", folder.display()))?;
        let run = words(&[&program, "push-look", push, &what, project]);
        let (is, output) = execute_unchecked("look", &run, Duration::from_secs(300), Some(&person))?;
        let last = output.lines().last().unwrap_or_default();
        if is != Is::Ok {
            return Err(last.trim_start_matches("FAILED: ").to_owned());
        }
        let look: push::Look =
            serde_json::from_str(last).map_err(|e| format!("git said something odd: {e}"))?;
        let request = self.add(Request {
            id: 0,
            by: name.to_owned(),
            run: words(&[&program, "push-now", push, &what, &look.commit]),
            title: look.title,
            about: format!("To {}\n\n{}", rule.url, look.about),
            is: Is::Waiting,
            asked: Some(Instant::now()),
            timeout: Duration::from_secs(600),
            show_output: true,
            person: Some(person),
            opens: Vec::new(),
        })?;
        Ok(Answer::Asked(request))
    }

    /// The same request again is the same one.
    fn add(&self, mut request: Request) -> Result<Request, String> {
        let mut state = self.state();
        let same = |r: &&Request| r.is == Is::Waiting && r.by == request.by && r.run == request.run;
        if let Some(waiting) = state.requests.iter().find(same) {
            return Ok(waiting.clone());
        }
        if state.requests.iter().filter(|r| matches!(r.is, Is::Waiting)).count() >= MOST_WAITING {
            return Err(format!("{MOST_WAITING} requests are waiting already"));
        }
        state.last_id += 1;
        request.id = state.last_id;
        state.requests.push(request.clone());
        while state.requests.len() > KEPT {
            let open = |r: &Request| matches!(r.is, Is::Waiting | Is::Running);
            match state.requests.iter().position(|r| !open(r)) {
                Some(oldest) => drop(state.requests.remove(oldest)),
                None => break,
            }
        }
        log("asked", &describe(&request));
        Ok(request)
    }

    fn approve(&self, name: &str, id: u64, shown: &[String], code: &str) -> Result<Answer, String> {
        let path = Path::new(APPROVERS).join(name);
        let secret = fs::read_to_string(&path)
            .ok()
            .map(Zeroizing::new)
            .and_then(|text| totp::from_base32(&text))
            .ok_or_else(|| format!("no authenticator yet. As root: ai-sudo set-up {name}"))?;
        let request = {
            let mut state = self.state();
            let wrong = state.wrong.entry(name.to_owned()).or_default();
            wrong.retain(|at| at.elapsed() < WRONG_WINDOW);
            if wrong.len() >= WRONG_MOST {
                return Err("too many wrong codes. Try again in 15 minutes".into());
            }
            if !use_code(&secret, name, code)? {
                wrong.push(Instant::now());
                log("wrong_code", &format!("by={name} id={id}"));
                return Err("this code is wrong or was used before. Wait for the next one".into());
            }
            wrong.clear();
            let request = state
                .requests
                .iter_mut()
                .find(|r| r.id == id && r.is == Is::Waiting && r.run == shown)
                .ok_or("this request is not waiting any more. The code is used up")?;
            request.is = Is::Running;
            request.clone()
        };
        log("approved", &format!("{} approver={name}", describe(&request)));
        Ok(self.run(&request, true))
    }

    fn answer(&self, door: Door, name: &str, message: Message) -> Result<Answer, String> {
        let all = door == Door::Approve;
        match message {
            Message::Commands => {
                let pushes = self.rules.pushes.iter().map(|p| {
                    let tags = if p.tags { ", or a new tag" } else { "" };
                    format!("push {} [{}{tags}]", p.name, p.branches.join("|"))
                });
                let machines = self.rules.machines.iter().map(|m| {
                    let code = if m.code { "" } else { "   (no code needed)" };
                    format!("ssh {}{code}", m.name)
                });
                let all = self.rules.commands.iter().map(Command::usage).chain(pushes);
                Ok(Answer::Commands(all.chain(machines).collect()))
            }
            Message::Ask { command, values } => self.ask(name, &command, &values),
            Message::Push { name: push, what, project } => self.push(name, &push, what, &project),
            Message::Ssh { names } => self.ssh(name, &names),
            Message::List => {
                let state = self.state();
                Ok(Answer::List(state.requests.iter().filter(|r| all || r.by == name).cloned().collect()))
            }
            Message::Approve { id, shown, code } => {
                let code = Zeroizing::new(code);
                if !all {
                    log("not_allowed", &format!("by={name} tried=approve"));
                    return Err("approving goes through the other door".into());
                }
                self.approve(name, id, &shown, &code)
            }
            Message::Refuse { id } => {
                let mut state = self.state();
                let mine = |r: &&mut Request| r.id == id && r.is == Is::Waiting && (all || r.by == name);
                let request = state.requests.iter_mut().find(mine).ok_or("no such request is waiting")?;
                request.is = Is::Refused;
                log("refused", &format!("{} refused_by={name}", describe(request)));
                Ok(Answer::Refused)
            }
        }
    }

    fn talk(&self, door: Door, name: &str, stream: &mut UnixStream) -> Result<(), String> {
        let answer = receive::<Message>(stream, Some(Duration::from_secs(5)))
            .and_then(|message| self.answer(door, name, message))
            .unwrap_or_else(Answer::Error);
        send(stream, &answer)
    }

    /// Who it is, from the kernel. At the door for approving also: is it outside every box?
    fn who(&self, door: Door, stream: &UnixStream) -> Result<(String, u32), String> {
        let peer = getsockopt(stream, PeerCredentials).map_err(|e| e.to_string())?;
        let name = self.names.get(&peer.uid()).ok_or("you are not on this machine's ai-sudo list")?;
        if door == Door::Approve {
            if !self.approves(name) {
                return Err("only a person on the approvers list can do this".into());
            }
            for space in ["pid", "user", "mnt"] {
                let look = |pid: &str| {
                    fs::read_link(format!("/proc/{pid}/ns/{space}"))
                        .map_err(|e| format!("can't see where you are, so this is refused: {e}"))
                };
                if look(&peer.pid().to_string())? != look("1")? {
                    return Err("approve in a normal terminal, not from inside a box or container".into());
                }
            }
        }
        Ok((name.clone(), peer.uid()))
    }

    fn welcome(self: &Arc<Self>, door: Door, mut stream: UnixStream) -> Result<(), String> {
        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
        let (name, uid) = match self.who(door, &stream) {
            Ok(who) => who,
            Err(why) => {
                log("not_allowed", &format!("why={why:?}"));
                return send(&mut stream, &Answer::Error(why));
            }
        };
        {
            let mut state = self.state();
            let talking = state.talking.entry((door, uid)).or_default();
            if *talking >= MOST_TALKING {
                return Err(format!("{name} has too many connections open"));
            }
            *talking += 1;
        }
        let daemon = Arc::clone(self);
        let work = move || {
            let _ = daemon.talk(door, &name, &mut stream);
            daemon.goodbye(door, uid);
        };
        thread::Builder::new().spawn(work).map(drop).map_err(|e| {
            self.goodbye(door, uid);
            e.to_string()
        })
    }

    fn goodbye(&self, door: Door, uid: u32) {
        if let Some(talking) = self.state().talking.get_mut(&(door, uid)) {
            *talking -= 1;
        }
    }

    fn keep(self: &Arc<Self>, door: Door, listener: &UnixListener) {
        for stream in listener.incoming() {
            if let Err(why) = stream.map_err(|e| e.to_string()).and_then(|s| self.welcome(door, s)) {
                log("dropped", &format!("why={why:?}"));
                thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

pub fn send<T: Serialize>(stream: &mut UnixStream, message: &T) -> Result<(), String> {
    let mut line = Zeroizing::new(serde_json::to_string(message).map_err(|e| e.to_string())?);
    line.push('\n');
    stream.write_all(line.as_bytes()).map_err(|e| e.to_string())
}

/// One line. `within` is for all of it, so that a slow sender can't stay for ever.
pub fn receive<T: for<'a> Deserialize<'a>>(
    stream: &mut UnixStream,
    within: Option<Duration>,
) -> Result<T, String> {
    let end = within.map(|time| Instant::now() + time);
    let limit = if within.is_some() { LONGEST_MESSAGE } else { 1 << 20 };
    // Wiped afterwards: there may be a code in it.
    let (mut line, mut part) =
        (Zeroizing::new(Vec::with_capacity(limit.min(1 << 16))), Zeroizing::new([0; 4096]));
    while !line.ends_with(b"\n") {
        if let Some(end) = end {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err("too slow".into());
            }
            stream.set_read_timeout(Some(left)).map_err(|e| e.to_string())?;
        }
        let count = stream.read(&mut part[..]).map_err(|e| e.to_string())?;
        if count == 0 {
            return Err("the connection ended early".into());
        }
        line.extend_from_slice(&part[..count]);
        if line.len() > limit {
            return Err("too long".into());
        }
    }
    serde_json::from_slice(&line).map_err(|e| format!("not understood: {e}"))
}

fn open(path: &str) -> Result<UnixListener, String> {
    let folder = Path::new(path).parent().ok_or("no folder")?;
    let open = || -> std::io::Result<UnixListener> {
        fs::create_dir_all(folder)?;
        fs::set_permissions(folder, fs::Permissions::from_mode(0o755))?;
        let _ = fs::remove_file(path);
        let listener = UnixListener::bind(path)?;
        // Anyone may knock: who it is comes from the kernel, and strangers are sent away.
        fs::set_permissions(path, fs::Permissions::from_mode(0o666))?;
        Ok(listener)
    };
    open().map_err(|e| format!("{path}: {e}"))
}

pub fn serve() -> Result<(), String> {
    let rules = rules::read(Path::new(RULES))?;
    let mut names = BTreeMap::new();
    for name in rules.askers.iter().chain(&rules.approvers) {
        names.insert(users::find(name)?.uid, name.clone());
    }
    files::only_root_changes(Path::new(STATE))?;
    let (asking, approving) = (open(ASK)?, open(APPROVE)?);
    log("ready", &format!("commands={}", rules.commands.len()));
    let daemon = Arc::new(Daemon { rules, names, state: Mutex::default(), looking: Mutex::default() });
    let other = Arc::clone(&daemon);
    thread::Builder::new().spawn(move || other.keep(Door::Ask, &asking)).map_err(|e| e.to_string())?;
    daemon.keep(Door::Approve, &approving);
    Ok(())
}
