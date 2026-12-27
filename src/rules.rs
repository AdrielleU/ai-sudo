//! /etc/ai-sudo/rules.toml: whose AI may ask, who approves, the only commands there are, and the box.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use crate::walls::Walls;
use crate::{files, users};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    pub askers: Vec<String>,
    pub approvers: Vec<String>,
    #[serde(default, rename = "command")]
    pub commands: Vec<Command>,
    #[serde(default, rename = "push")]
    pub pushes: Vec<Push>,
    /// Machines that the box may reach with SSH.
    #[serde(default, rename = "ssh")]
    pub machines: Vec<Machine>,
    /// What a command started with `ai-sudo box` gets to see.
    #[serde(default, rename = "box")]
    pub walls: Walls,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub name: String,
    /// The program and its arguments. `{app}` as a whole argument is filled in from `values`. No shell.
    pub run: Vec<String>,
    /// For each blank, the only values it can have, in the order they are given when asking.
    #[serde(default)]
    pub values: BTreeMap<String, Vec<String>>,
    /// false: runs at once, without a person. For looking, not for changing.
    #[serde(default = "yes")]
    pub code: bool,
    /// Whether the one who asked may read what it printed.
    #[serde(default)]
    pub show_output: bool,
    #[serde(default = "ten_minutes")]
    pub timeout_seconds: u64,
}

/// A project that may be pushed, always with a person's code.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Push {
    pub name: String,
    pub url: String,
    pub branches: Vec<String>,
    /// Whether new tags may be pushed too: for releases.
    #[serde(default)]
    pub tags: bool,
}

/// A machine that the box may reach with SSH, as one user, with a key that the box never sees.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Machine {
    pub name: String,
    pub host: String,
    #[serde(default = "ssh_port")]
    pub port: u16,
    pub user: String,
    pub key: String,
    /// false: the box may connect without a person. For a key that can do little there.
    #[serde(default = "yes")]
    pub code: bool,
    /// How long new connections are possible after a code.
    #[serde(default = "an_hour")]
    pub minutes: u64,
}

fn ssh_port() -> u16 {
    22
}

fn an_hour() -> u64 {
    60
}

impl Machine {
    fn check(&self) -> Result<(), String> {
        let address = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':');
        if !plain(&self.name) || self.name.contains('/') || !plain(&self.user) || self.user.contains('/') {
            return Err("name and user can have letters, numbers, dots and dashes".into());
        }
        if self.host.is_empty() || self.host.starts_with('-') || !self.host.chars().all(address) {
            return Err("host is a name or an address".into());
        }
        match self.user.as_str() {
            "root" => {
                Err("not as root: use an ordinary user there, and ai-sudo on that machine for the rest"
                    .into())
            }
            "git" => Err("this key could push to every project it knows: use [[push]] for that".into()),
            _ if self.minutes == 0 || self.minutes > 1440 => Err("minutes: 1 to 1440 (a day)".into()),
            _ if !self.key.starts_with(['/', '~']) => Err("key: the whole path, or ~/...".into()),
            _ => Ok(()),
        }
    }
}

/// Fits a file name and a git name, and can't be mistaken for an option.
fn plain(name: &str) -> bool {
    let known = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/');
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.len() <= 100
        && name.chars().all(known)
        && !["..", "//", "/."].iter().any(|bad| name.contains(bad))
        && !name.ends_with(['.', '/'])
        && !name.ends_with(".lock")
}

impl Push {
    pub fn allows(&self, what: &str) -> bool {
        plain(what) && (self.tags || self.branches.iter().any(|b| b == what))
    }

    fn check(&self) -> Result<(), String> {
        if !plain(&self.name) || self.name.contains('/') {
            return Err("the name can have letters, numbers, dots and dashes".into());
        }
        if self.branches.is_empty() || !self.branches.iter().all(|b| plain(b)) {
            return Err("name at least one branch".into());
        }
        let known =
            ["https://", "ssh://", "git@", "file:///"].iter().any(|start| self.url.starts_with(start));
        if !known || self.url.chars().any(|c| c.is_control() || c == ' ') {
            return Err("the url starts with https://, ssh:// or git@".into());
        }
        Ok(())
    }
}

fn yes() -> bool {
    true
}

fn ten_minutes() -> u64 {
    600
}

fn blank(part: &str) -> Option<&str> {
    part.strip_prefix('{')?.strip_suffix('}')
}

impl Command {
    fn blanks(&self) -> Vec<&str> {
        self.run.iter().filter_map(|part| blank(part)).collect()
    }

    pub fn usage(&self) -> String {
        let blanks = self
            .blanks()
            .into_iter()
            .map(|b| format!(" {}", self.values.get(b).map(|v| v.join("|")).unwrap_or_default()));
        let code = if self.code { "" } else { "   (no code needed)" };
        format!("{}{}{code}", self.name, blanks.collect::<String>())
    }

    /// The exact command, or why not.
    pub fn fill(&self, given: &[String]) -> Result<Vec<String>, String> {
        let blanks = self.blanks();
        if blanks.len() != given.len() {
            return Err(format!("use it as: {}", self.usage()));
        }
        let mut given = given.iter();
        let mut full = Vec::new();
        for part in &self.run {
            match blank(part).and_then(|b| self.values.get(b)) {
                None => full.push(part.clone()),
                Some(allowed) => match given.next().filter(|value| allowed.contains(value)) {
                    Some(value) => full.push(value.clone()),
                    None => return Err(format!("not on the list. Use it as: {}", self.usage())),
                },
            }
        }
        Ok(full)
    }

    fn check(&self) -> Result<(), String> {
        let program = self.run.first().ok_or("run is empty")?;
        if !program.starts_with('/') {
            return Err(format!("{program}: write the whole path of the program"));
        }
        for (name, values) in &self.values {
            if values.is_empty() || !self.blanks().contains(&name.as_str()) {
                return Err(format!("values.{name} is empty or not used in run"));
            }
        }
        if let Some(b) = self.blanks().into_iter().find(|b| !self.values.contains_key(*b)) {
            return Err(format!("say which values {{{b}}} can have"));
        }
        self.run.iter().chain(self.values.values().flatten()).try_for_each(|part| safe_part(part))
    }
}

/// Everything in a command that is a file must be one that only root can change: scripts and folders too.
pub fn safe_part(part: &str) -> Result<(), String> {
    if part.chars().any(char::is_control) {
        return Err("control characters do not belong in a command".into());
    }
    let path = Path::new(part);
    if path.is_absolute() { files::only_root_changes(path) } else { Ok(()) }
}

/// Only the parts about the box. That one runs as the person who starts it, so it matters less who wrote them.
pub fn walls(path: &Path) -> Result<(Walls, Vec<Machine>), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let rules: Rules = toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    for machine in &rules.machines {
        machine.check().map_err(|why| format!("ssh {}: {why}", machine.name))?;
    }
    Ok((rules.walls, rules.machines))
}

/// The rule for pushing `what` of this project.
pub fn push(name: &str, what: &str) -> Result<Push, String> {
    let rule = read(Path::new(crate::daemon::RULES))?.pushes.into_iter().find(|push| push.name == name);
    rule.filter(|push| push.allows(what)).ok_or_else(|| "this may not be pushed".into())
}

pub fn read(path: &Path) -> Result<Rules, String> {
    files::only_root_changes(path)?;
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let rules: Rules = toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    if rules.askers.is_empty() || rules.approvers.is_empty() {
        return Err("name at least one of askers and one of approvers".into());
    }
    for name in rules.askers.iter().chain(&rules.approvers) {
        if users::find(name)?.uid == 0 {
            return Err(format!("{name} is root, who needs none of this"));
        }
    }
    let mut names = std::collections::BTreeSet::new();
    for command in &rules.commands {
        command.check().map_err(|why| format!("command {}: {why}", command.name))?;
        if !names.insert(&command.name) {
            return Err(format!("command {} is there twice", command.name));
        }
    }
    let mut names = std::collections::BTreeSet::new();
    for push in &rules.pushes {
        push.check().map_err(|why| format!("push {}: {why}", push.name))?;
        if !names.insert(&push.name) {
            return Err(format!("push {} is there twice", push.name));
        }
    }
    let mut names = std::collections::BTreeSet::new();
    for machine in &rules.machines {
        machine.check().map_err(|why| format!("ssh {}: {why}", machine.name))?;
        if !names.insert(&machine.name) {
            return Err(format!("ssh {} is there twice", machine.name));
        }
    }
    Ok(rules)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn restart() -> Command {
        let text = "name = 'restart'\nrun = ['/x', 'restart', '{app}']\nvalues.app = ['web', 'mail']";
        toml::from_str(text).expect("a good example")
    }

    fn fill(given: &[&str]) -> Result<Vec<String>, String> {
        restart().fill(&given.iter().map(|g| (*g).to_owned()).collect::<Vec<_>>())
    }

    #[test]
    fn only_harmless_logins_fit() {
        let machine = |more: &str| -> Result<(), String> {
            let text = format!("name = 'web'\nhost = '10.0.0.1'\nkey = '~/.ssh/web'\n{more}");
            toml::from_str::<Machine>(&text).map_err(|e| e.to_string())?.check()
        };
        assert_eq!(machine("user = 'ann'"), Ok(()));
        for wrong in
            ["user = 'root'", "user = 'git'", "user = '-x'", "user = 'a b'", "user = 'ann'\nminutes = 0", ""]
        {
            assert!(machine(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn only_listed_branches_and_plain_tags_fit() {
        let mut push: Push =
            toml::from_str("name = 'site'\nurl = 'https://x/y'\nbranches = ['main']").expect("good");
        assert!(push.check().is_ok() && push.allows("main") && !push.allows("v1.0.0"));
        push.tags = true;
        assert!(push.allows("v1.0.0"));
        for wrong in ["", "-f", "+main", "a:b", "../x", "a..b", "a b", "x.lock", "refs/", ".x", "a/.b", "a\n"]
        {
            assert!(!push.allows(wrong), "{wrong:?}");
        }
        push.url = "ext::sh -c id".into();
        assert!(push.check().is_err());
    }

    #[test]
    fn only_listed_values_fit() {
        assert!(restart().code, "a code unless the rule says otherwise");
        assert_eq!(fill(&["web"]).expect("listed"), ["/x", "restart", "web"]);
        for wrong in [&["web; reboot"][..], &["--all"], &["web", "mail"], &[], &["WEB"], &[""]] {
            assert!(fill(wrong).is_err(), "{wrong:?}");
        }
    }
}
