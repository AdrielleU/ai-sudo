//! `%APPDATA%\ai-sudo\rules.toml`: what the box shows, and which of the two locks is the usual one.

use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

pub const EXAMPLE: &str = include_str!("../rules.example.toml");

#[derive(Deserialize, Clone, Copy, PartialEq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Lock {
    #[default]
    Native,
    Wsl,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct Rules {
    #[serde(rename = "use")]
    pub lock: Lock,
    #[serde(rename = "box")]
    pub walls: Walls,
    pub wsl: Wsl,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct Walls {
    pub write: Vec<String>,
    pub read: Vec<String>,
    pub keep_env: Vec<String>,
    pub localhost: bool,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct Wsl {
    pub distribution: String,
}

pub fn read(path: &Path) -> Result<Rules, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Without the `\\?\` that Windows puts before a real path.
fn plain(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => path,
    }
}

fn is_link(path: &Path) -> bool {
    // Also true for a junction, the kind of link that anyone may make on Windows.
    fs::symlink_metadata(path).is_ok_and(|about| about.file_type().is_symlink())
        || fs::read_link(path).is_ok()
}

fn below(path: &Path, folder: &Path) -> bool {
    let small = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    small(path).starts_with(small(folder))
}

/// The folders that the box may change, and the ones that it may only read. `closed` must stay out of it.
pub fn folders(
    walls: &Walls,
    home: &Path,
    closed: &[PathBuf],
) -> Result<(Vec<PathBuf>, Vec<PathBuf>), String> {
    let whole = |text: &str| match text.strip_prefix("~/").or_else(|| text.strip_prefix("~\\")) {
        Some(rest) => home.join(rest),
        None => PathBuf::from(text),
    };
    let real = |path: &Path| path.canonicalize().map(plain);
    let home_real = real(home).map_err(|e| format!("your home folder: {e}"))?;
    let changeable: Vec<PathBuf> = walls.write.iter().filter_map(|text| real(&whole(text)).ok()).collect();
    let check = |text: &String| {
        let path = whole(text);
        if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
            return Err(format!("{text}: write a whole path, or one that starts with ~/"));
        }
        // A command in an earlier box could have made such a link, to be shown something else of yours now.
        for part in path.ancestors().filter(|part| is_link(part)) {
            let holder = part.parent().and_then(|parent| real(parent).ok()).unwrap_or_default();
            if changeable.iter().any(|folder| below(&holder, folder)) {
                return Err(format!(
                    "{text}: {} is a link in a folder that the box may change",
                    part.display()
                ));
            }
        }
        let found = real(&path).map_err(|e| format!("{text}: {e}"))?;
        for p in [&path, &found] {
            if p.parent().is_none() || below(home, p) || below(&home_real, p) {
                return Err(format!(
                    "{text}: this would open the box. Name the folders inside it that are needed"
                ));
            }
            if let Some(shut) = closed.iter().find(|shut| below(shut, p) || below(p, shut)) {
                return Err(format!("{text}: the box must not reach {}", shut.display()));
            }
        }
        Ok(found)
    };
    let write = walls.write.iter().map(check).collect::<Result<Vec<_>, _>>()?;
    let read = walls.read.iter().map(check).collect::<Result<Vec<_>, _>>()?;
    // Windows adds up what is allowed, so a read-only folder inside a writable one would be writable.
    for part in &read {
        if let Some(outer) = write.iter().find(|outer| below(part, outer)) {
            return Err(format!(
                "{} is inside {}, and can't be read-only there",
                part.display(),
                outer.display()
            ));
        }
    }
    Ok((write, read))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_example_is_good() {
        let rules: Rules = toml::from_str(EXAMPLE).expect("good");
        assert_eq!((rules.lock, rules.walls.localhost), (Lock::Native, false));
        assert!(toml::from_str::<Rules>("use = \"none\"").is_err());
        assert!(toml::from_str::<Rules>("[box]\nwrit = []").is_err());
    }

    #[test]
    fn folders_that_open_the_box_are_refused() {
        let top = std::env::temp_dir().join(format!("ai-sudo-rules-{}", std::process::id()));
        let home = top.join("home");
        for folder in ["work/live", "tool", "settings/ai-sudo"] {
            fs::create_dir_all(home.join(folder)).expect("a folder");
        }
        let top = plain(top.canonicalize().expect("a folder"));
        let home = top.join("home");
        let closed = [home.join("settings/ai-sudo")];
        let try_it = |write: &str, read: &str| {
            let walls = Walls { write: vec![write.into()], read: vec![read.into()], ..Walls::default() };
            folders(&walls, &home, &closed)
        };
        let (write, read) = try_it("~/work", "~/tool").expect("good");
        assert_eq!((write, read), (vec![home.join("work")], vec![home.join("tool")]));
        let above = top.display().to_string();
        for wrong in ["~/", above.as_str(), "work", "~/tool/../..", "~/none", "~/settings", "~/work/live"] {
            assert!(try_it("~/work", wrong).is_err(), "{wrong}");
        }
        fs::remove_dir_all(top).expect("removed");
    }
}
