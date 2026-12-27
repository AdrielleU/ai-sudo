//! Local users, from /etc/passwd.

use std::fs;

#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub name: String,
    pub uid: u32,
    pub gid: u32,
    pub home: String,
}

fn list() -> Result<Vec<Person>, String> {
    let all = fs::read_to_string("/etc/passwd").map_err(|e| format!("/etc/passwd: {e}"))?;
    Ok(all.lines().filter_map(parse).collect())
}

fn parse(line: &str) -> Option<Person> {
    let fields: Vec<&str> = line.split(':').collect();
    let [name, _, uid, gid, _, home, _] = fields[..] else { return None };
    Some(Person { name: name.into(), uid: uid.parse().ok()?, gid: gid.parse().ok()?, home: home.into() })
}

pub fn find(name: &str) -> Result<Person, String> {
    let person = list()?.into_iter().find(|person| person.name == name);
    person.ok_or_else(|| format!("there is no user {name} on this machine"))
}

pub fn with_uid(uid: u32) -> Result<Person, String> {
    let person = list()?.into_iter().find(|person| person.uid == uid);
    person.ok_or_else(|| format!("there is no user with the number {uid} on this machine"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_read_whole_or_not_at_all() {
        let ann = parse("ann:x:1001:1002:Ann:/home/ann:/bin/sh").expect("a whole line");
        assert_eq!(
            (ann.name.as_str(), ann.uid, ann.gid, ann.home.as_str()),
            ("ann", 1001, 1002, "/home/ann")
        );
        for wrong in ["", "ann:x:1001", "ann:x:no:1:::", "ann:x:1:1::/:/bin/sh:more"] {
            assert_eq!(parse(wrong), None, "{wrong}");
        }
    }
}
