//! `git push` with a person's code.
//!
//! The project folder belongs to the AI: its git settings and hooks can start any program. So nothing outside the box
//! runs git in it. The commits are copied into a clean repository (the reading side runs in the box), the person
//! sees what is new there, and exactly that commit is pushed from there, with the person's own login.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::rules::Push;

pub const FOLDER: &str = "/var/lib/ai-sudo-push";
const LONGEST: usize = 3000;

/// What the person will see, and the commit it is about.
#[derive(Serialize, Deserialize)]
pub struct Look {
    pub commit: String,
    pub title: String,
    pub about: String,
}

fn git(repository: &Path, arguments: &[&str]) -> Result<String, String> {
    let done = Command::new("git")
        .arg("--git-dir")
        .arg(repository)
        .args(["-c", "core.hooksPath=/dev/null", "-c", "fetch.fsckObjects=true", "-c", "gc.auto=0"])
        .args(arguments)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .output()
        .map_err(|e| format!("git: {e}"))?;
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_owned();
    if done.status.success() {
        return Ok(text(&done.stdout));
    }
    let why: Vec<char> = text(&done.stderr).chars().collect();
    Err(format!("git {}: {}", arguments[0], why[why.len().saturating_sub(500)..].iter().collect::<String>()))
}

fn clean(person: &str, rule: &Push) -> PathBuf {
    Path::new(FOLDER).join(person).join(format!("{}.git", rule.name))
}

fn full(rule: &Push, what: &str) -> String {
    let kind = if rule.branches.iter().any(|b| b == what) { "heads" } else { "tags" };
    format!("refs/{kind}/{what}")
}

/// Runs as the person, without the AI's settings. Nothing is pushed.
pub fn look(person: &str, rule: &Push, what: &str, project: &str) -> Result<Look, String> {
    let repository = clean(person, rule);
    if !repository.exists() {
        let path = repository.display().to_string();
        git(&repository, &["init", "-q", "--bare", "--template=", &path])?;
    }
    let git = |arguments: &[&str]| git(&repository, arguments);
    let wanted = full(rule, what);
    let there = git(&["ls-remote", &rule.url, &wanted])?;
    let quiet = ["fetch", "-q", "--no-tags", "--no-recurse-submodules"];

    let asked = format!("refs/asked/{what}");
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let reader = format!("--upload-pack={} box-reader git-upload-pack", program.display());
    git(&[&quiet[..], &[&reader, project, &format!("+{wanted}:{asked}")]].concat())?;
    let commit = git(&["rev-parse", "--verify", &asked])?;

    // Every branch that this rule allows, as it is on the server now.
    let mut known = Vec::new();
    for branch in &rule.branches {
        if !git(&["ls-remote", &rule.url, &format!("refs/heads/{branch}")])?.is_empty() {
            let local = format!("refs/there/{branch}");
            git(&[&quiet[..], &[&rule.url, &format!("+refs/heads/{branch}:{local}")]].concat())?;
            known.push(local);
        }
    }
    if wanted.starts_with("refs/tags/") {
        if !there.is_empty() {
            return Err(format!("{what} is on the server already, and a tag is never moved"));
        }
        let inside = |branch: &String| git(&["merge-base", "--is-ancestor", &asked, branch]).is_ok();
        if !known.iter().any(inside) {
            return Err("push the branch first: this tag is for a commit that is not on the server".into());
        }
        let about = git(&["log", "-1", "--format=%h %s", &format!("{asked}^{{commit}}")])?;
        return Ok(Look { commit, title: format!("push the tag {what} of {}", rule.name), about });
    }
    let local = format!("refs/there/{what}");
    if !known.contains(&local) {
        let about = git(&["log", "-15", "--format=%h %s", &asked])?;
        return Ok(Look {
            commit,
            title: format!("push {what} of {}, for the first time", rule.name),
            about,
        });
    }
    if git(&["merge-base", "--is-ancestor", &local, &asked]).is_err() {
        return Err(format!("{what} on the server has commits that are missing here. Fetch them first"));
    }
    let range = format!("{local}..{asked}");
    let count = git(&["rev-list", "--count", &range])?;
    if count == "0" {
        return Err("there is nothing new to push. Is it committed?".into());
    }
    let mut about = git(&["log", "-15", "--format=%h %s", &range])?;
    let diff = |options: &[&str]| git(&[&["diff", "--no-ext-diff", "--no-textconv"], options].concat());
    let workflows = diff(&["--name-only", &local, &asked, "--", ".github"])?;
    if !workflows.is_empty() {
        about.push_str("\n\nCHANGES WHAT GITHUB RUNS:\n");
        about.push_str(&workflows);
    }
    about.push_str("\n\n");
    about.push_str(&diff(&["--stat=100", "--stat-count=20", &local, &asked])?);
    let commits = if count == "1" { "commit" } else { "commits" };
    let about = about.chars().filter(|c| !c.is_control() || *c == '\n').take(LONGEST).collect();
    Ok(Look { commit, title: format!("push {what} of {}: {count} new {commits}", rule.name), about })
}

/// Runs as the person, after the code. Git itself refuses when the server has moved on since.
pub fn now(person: &str, rule: &Push, what: &str, commit: &str) -> Result<(), String> {
    let target = format!("{commit}:{}", full(rule, what));
    git(&clean(person, rule), &["push", "-q", "--no-follow-tags", &rule.url, &target]).map(drop)
}
