//! ai-sudo: start an AI in a locked box; what it needs beyond that, a person approves with a code from their authenticator app.

mod daemon;
mod files;
mod push;
mod rules;
mod ssh;
mod totp;
mod users;
mod walls;

use std::fs;
use std::io::{IsTerminal, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

use daemon::{Answer, Is, Message, Request};
use qrcodegen::{QrCode, QrCodeEcc};
use zeroize::Zeroizing;

const HELP: &str = "\
ai-sudo: start an AI in a locked box; what it needs beyond that, a person approves with a code from their authenticator app.

You:
  ai-sudo claude                starts it (or any other program) as you, in the box: without your keys, sudo, and
                                other folders and programs. If its name is also a word below: ai-sudo box NAME
  ai-sudo list                  what is waiting
  ai-sudo approve NUMBER        shows exactly what would happen, asks for your code, and does it
  ai-sudo refuse NUMBER
The AI, in the box:
  ai-sudo commands              what can be asked for here
  ai-sudo ask COMMAND [VALUE]   ask; it runs once you approve it
  ai-sudo push NAME [WHAT]      in a project's folder: ask to push a branch or a tag
  ssh NAME                      a listed machine; the first time it waits up to 2 minutes for your approval
  ai-sudo list                  what was asked, and how it went
Root:
  ai-sudo check                 is /etc/ai-sudo/rules.toml good?
  ai-sudo set-up [NAME] [--new] starts the service, and shows a QR code and a secret key for the authenticator app of
                                an approver (you, without NAME); --new makes new ones, and the old ones stop at once
  ai-sudo daemon                started by systemd
On a server:
  ai-sudo login                 for authorized_keys: whoever comes in with that key is in a box there

The code is the 6 digits that an authenticator app shows (any app; nothing is sent to you). Type it only into
'ai-sudo approve', in a normal terminal. Never give it to the AI.";

fn call(door: &str, message: &Message) -> Result<Answer, String> {
    let mut stream = UnixStream::connect(door).map_err(|e| {
        if door == daemon::APPROVE && std::env::var_os("AI_SUDO_BOX").is_some() {
            return "this works only outside the box, in a normal terminal".to_owned();
        }
        format!("ai-sudo is not running here ({door}: {e})")
    })?;
    // Someone who is not allowed gets the answer before the question is read: then that answer counts.
    let sent = daemon::send(&mut stream, message);
    match daemon::receive(&mut stream, None).map_err(|why| sent.err().unwrap_or(why))? {
        Answer::Error(why) => Err(why),
        answer => Ok(answer),
    }
}

fn line(request: &Request) -> String {
    let is = match &request.is {
        Is::Waiting => "waiting for a person".to_owned(),
        Is::Running => "running".to_owned(),
        Is::Ok => "ok".to_owned(),
        Is::Failed(why) => format!("FAILED: {why}"),
        Is::Refused => "refused".to_owned(),
        Is::Expired => "expired".to_owned(),
    };
    format!("{}  {}  (asked by {}, {is})", request.id, request.title, request.by)
}

fn prompt(question: &str) -> Result<Zeroizing<String>, String> {
    print!("{question}");
    std::io::stdout().flush().map_err(|e| e.to_string())?;
    let mut typed = Zeroizing::new(String::with_capacity(256));
    std::io::stdin().read_line(&mut typed).map_err(|e| e.to_string())?;
    Ok(Zeroizing::new(typed.split_whitespace().collect()))
}

fn number(text: &str) -> Result<u64, String> {
    text.parse().map_err(|_| format!("{text} is not a number from: ai-sudo list"))
}

fn requests() -> Result<Vec<Request>, String> {
    let everything = call(daemon::APPROVE, &Message::List);
    match everything.or_else(|_| call(daemon::ASK, &Message::List))? {
        Answer::List(requests) => Ok(requests),
        _ => Err("a strange answer".into()),
    }
}

fn show(answer: Answer) -> Result<(), String> {
    match answer {
        Answer::Commands(all) => println!("{}", all.join("\n")),
        Answer::Asked(request) => {
            println!("{}\nA person approves it with: ai-sudo approve {}", line(&request), request.id);
        }
        Answer::Refused => println!("refused: it will not run"),
        Answer::Ran { request, output } => {
            if let Some(output) = output {
                // A program's output could hold codes that redraw the screen.
                let plain = output.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t'));
                print!("{}", plain.collect::<String>());
            }
            println!("{}", line(&request));
            if request.is != Is::Ok {
                return Err("the command did not end well".into());
            }
        }
        Answer::Open | Answer::List(_) | Answer::Error(_) => {}
    }
    Ok(())
}

fn approve(id: u64) -> Result<(), String> {
    let waiting = |r: &Request| r.id == id && r.is == Is::Waiting;
    let request = requests()?.into_iter().find(waiting).ok_or("no such request is waiting")?;
    if request.about.is_empty() {
        println!("As root, exactly this:\n\n  {}\n\nAsked by {}.", request.title, request.by);
    } else {
        println!("{}\n{}\n\nAsked by {}.", request.title, request.about, request.by);
    }
    let code = prompt("Code from your authenticator app: ")?;
    show(call(daemon::APPROVE, &Message::Approve { id, shown: request.run, code: code.to_string() })?)
}

/// A screen of its own for the key, like an editor has: afterwards it is not in what you can scroll back to.
struct OwnScreen(bool);

impl OwnScreen {
    fn open() -> Self {
        let terminal = std::io::stdout().is_terminal();
        if terminal {
            print!("\x1b[?1049h\x1b[H\x1b[2J");
        }
        Self(terminal)
    }
}

impl Drop for OwnScreen {
    fn drop(&mut self) {
        if self.0 {
            print!("\x1b[H\x1b[2J\x1b[?1049l");
            let _ = std::io::stdout().flush();
        }
    }
}

/// The QR code that authenticator apps scan, drawn with half blocks. None when the window is too small for it.
fn qr(name: &str, key: &str) -> Result<Option<Zeroizing<String>>, String> {
    let host = fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    let host: String = host.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(20).collect();
    let words = Zeroizing::new(format!("otpauth://totp/ai-sudo:{name}@{host}?secret={key}&issuer=ai-sudo"));
    let code = QrCode::encode_text(&words, QrCodeEcc::Low).map_err(|e| e.to_string())?;
    let edge = 2;
    let (first, last) = (-edge, code.size() + edge);

    let size =
        Command::new("stty").arg("size").stdin(Stdio::inherit()).output().map_err(|e| e.to_string())?;
    let size = String::from_utf8_lossy(&size.stdout).into_owned();
    let mut size = size.split_whitespace().filter_map(|n| n.parse::<i32>().ok());
    let (rows, columns) = (size.next().unwrap_or(0), size.next().unwrap_or(0));
    if rows < (last - first + 1) / 2 + 7 || columns < (last - first).max(90) {
        return Ok(None);
    }
    let mut picture = Zeroizing::new(String::with_capacity(16_384));
    for y in (first..last).step_by(2) {
        picture.push_str("\x1b[38;5;16;48;5;231m"); // black on white, whatever the colours of the terminal
        for x in first..last {
            picture.push(match (code.get_module(x, y), code.get_module(x, y + 1)) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            });
        }
        picture.push_str("\x1b[0m\n");
    }
    Ok(Some(picture))
}

/// The first time after a package was installed: rules that let nothing in yet, and the service.
fn first_time(name: &str) -> Result<(), String> {
    let path = Path::new(daemon::RULES);
    if !path.exists() {
        users::find(name)?;
        let example = include_str!("../dist/rules.example.toml").replace("\"ann\"", &format!("\"{name}\""));
        let write = || -> std::io::Result<()> {
            fs::File::create_new(path)?.write_all(example.as_bytes())?;
            fs::set_permissions(path, fs::Permissions::from_mode(0o644))
        };
        write().map_err(|e| format!("{}: {e}", path.display()))?;
    }
    if Path::new("/run/systemd/system").exists() {
        let started = Command::new("systemctl").args(["enable", "-q", "--now", "ai-sudo"]).status();
        let started = started.map_err(|e| format!("systemctl: {e}"))?.success();
        // systemd does not wait for it, but the code that comes next needs what the service makes.
        let answers = || {
            std::thread::sleep(Duration::from_millis(100));
            UnixStream::connect(daemon::APPROVE).is_ok()
        };
        if !started || !(0..50).any(|_| answers()) {
            return Err("the service did not start. See: journalctl -u ai-sudo".into());
        }
    }
    Ok(())
}

fn set_up(name: Option<&str>, new: bool) -> Result<(), String> {
    if !nix::unistd::geteuid().is_root() {
        return Err("only root can do this".into());
    }
    let caller = std::env::var("SUDO_USER").ok().filter(|caller| caller != "root");
    let name = name.or(caller.as_deref()).ok_or("say who approves: ai-sudo set-up NAME")?;
    first_time(name)?;
    let rules = rules::read(Path::new(daemon::RULES))?;
    if !rules.approvers.iter().any(|a| a == name) {
        return Err(format!("{name} is not on the approvers list in {}", daemon::RULES));
    }
    let path = Path::new(daemon::APPROVERS).join(name);
    if path.exists() && !new {
        return Err(format!("{name} has one. To replace it: ai-sudo set-up {name} --new"));
    }
    files::only_root_changes(Path::new(daemon::APPROVERS))?;
    let mut secret = Zeroizing::new([0; 20]);
    let mut random = fs::File::open("/dev/urandom").map_err(|e| e.to_string())?;
    random.read_exact(&mut secret[..]).map_err(|e| e.to_string())?;
    let text = totp::to_base32(&secret[..]);
    let screen = OwnScreen::open();
    let picture = if screen.0 { qr(name, &text)? } else { None };
    if let Some(picture) = &picture {
        print!("{}", picture.as_str());
        println!("Scan this QR code with your authenticator app, or type this secret key into it:");
    } else {
        println!("Type this secret key into your authenticator app (time based, 6 digits):");
        if screen.0 {
            println!("For a QR code instead: stop with Ctrl-C, make this window larger, and start again.");
        }
    }
    println!("\n{}\n", text.as_str());
    println!("Any authenticator app will do. It is shown once; an AI outside the box could read it now.");
    let mut question = "Code that the app shows now: ";
    let mut tries = 0;
    while !daemon::use_code(&secret[..], name, &prompt(question)?)? {
        tries += 1;
        if tries == 3 {
            return Err(
                "those codes do not match. Nothing was changed. Is the time right on both devices?".into()
            );
        }
        question = "That one does not match. Wait for the next code, then type it: ";
    }
    files::replace(&path, &text)?;
    drop(screen);
    println!("ok: {name} approves with this app from now on");
    println!("What the AI may see is in {}. Start one with: ai-sudo claude", daemon::RULES);
    Ok(())
}

fn me() -> Result<String, String> {
    users::with_uid(nix::unistd::getuid().as_raw()).map(|person| person.name)
}

fn run(arguments: &[&str]) -> Result<(), String> {
    match arguments {
        ["commands"] => show(call(daemon::ASK, &Message::Commands)?),
        ["ask", command, values @ ..] => {
            let values = values.iter().map(|v| (*v).to_owned()).collect();
            show(call(daemon::ASK, &Message::Ask { command: (*command).to_owned(), values })?)
        }
        ["push", name, what @ ..] if what.len() < 2 => {
            let project = std::env::current_dir().map_err(|e| e.to_string())?.display().to_string();
            let what = what.first().map(|w| (*w).to_owned());
            show(call(daemon::ASK, &Message::Push { name: (*name).to_owned(), what, project })?)
        }
        ["push-look", name, what, project] => {
            let look = push::look(&me()?, &rules::push(name, what)?, what, project)?;
            println!("{}", serde_json::to_string(&look).map_err(|e| e.to_string())?);
            Ok(())
        }
        ["push-now", name, what, commit] => push::now(&me()?, &rules::push(name, what)?, what, commit),
        ["list"] => {
            let all = requests()?;
            all.iter().for_each(|request| println!("{}", line(request)));
            if all.is_empty() {
                println!("nothing was asked");
            }
            Ok(())
        }
        ["approve", id] => approve(number(id)?),
        ["refuse", id] => show(call(daemon::APPROVE, &Message::Refuse { id: number(id)? })?),
        ["check"] => {
            let rules = rules::read(Path::new(daemon::RULES))?;
            println!("ok: {} commands", rules.commands.len());
            Ok(())
        }
        ["set-up"] => set_up(None, false),
        ["set-up", "--new"] => set_up(None, true),
        ["set-up", name] => set_up(Some(name), false),
        ["set-up", name, "--new"] => set_up(Some(name), true),
        ["--version"] => {
            println!("ai-sudo {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["daemon"] => daemon::serve(),
        [word, ..] if !OWN.contains(word) && !word.starts_with('-') => Err(format!(
            "{word} is not installed here, or not in your PATH. All that ai-sudo can do: ai-sudo help"
        )),
        _ => Err(HELP.to_owned()),
    }
}

/// Words that this program knows itself. Any other first word is a program to start in the box.
const OWN: [&str; 12] = [
    "ask",
    "approve",
    "check",
    "commands",
    "daemon",
    "list",
    "login",
    "push",
    "push-look",
    "push-now",
    "refuse",
    "set-up",
];

fn is_program(word: &str) -> bool {
    let in_path =
        |path: std::ffi::OsString| std::env::split_paths(&path).any(|folder| folder.join(word).is_file());
    !OWN.contains(&word)
        && !word.starts_with('-')
        && (word.contains('/') || std::env::var_os("PATH").is_some_and(in_path))
}

fn boxed(rules: &str, command: &[&str]) -> Result<u8, String> {
    if command.is_empty() {
        return Err("say which command to start: ai-sudo box COMMAND".into());
    }
    let (walls, machines) = rules::walls(Path::new(rules))?;
    walls::enter(&walls, &machines, command)
}

fn without_ssh(command: &[&str]) -> Result<u8, String> {
    let (walls, _) = rules::walls(Path::new(daemon::RULES))?;
    walls::enter(&walls, &[], command)
}

/// For a key in authorized_keys on a server: whoever comes in with it is in a box there. No SSH on to others.
fn login() -> Result<u8, String> {
    match std::env::var("SSH_ORIGINAL_COMMAND") {
        Ok(command) => without_ssh(&["/bin/bash", "-c", &command]),
        Err(_) => without_ssh(&["/bin/bash"]),
    }
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    if matches!(arguments[..], [] | ["help" | "--help" | "-h"]) {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if let Some(answer) = ssh::confirm(&arguments) {
        return if answer.is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    let boxed = match &arguments[..] {
        ["box", "--rules", file, command @ ..] => Some(boxed(file, command)),
        ["box", command @ ..] => Some(boxed(daemon::RULES, command)),
        ["box-inside", plan] => Some(walls::inside(plan)),
        ["login"] => Some(login()),
        // The reading side of a push: a box as well, without SSH.
        ["box-reader", command @ ..] => Some(without_ssh(command)),
        [program, ..] if is_program(program) => Some(boxed(daemon::RULES, &arguments)),
        _ => None,
    };
    if let Some(Ok(code)) = boxed {
        return ExitCode::from(code);
    }
    match boxed.map_or_else(|| run(&arguments), |result| result.map(drop)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("FAILED: {}", why.trim());
            ExitCode::FAILURE
        }
    }
}
