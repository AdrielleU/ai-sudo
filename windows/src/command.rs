//! Finds a program as Windows would, and writes the one line of text that Windows starts it with.

use std::path::{Path, PathBuf};

/// `claude` is `claude.exe` or `claude.cmd` in one of the folders of PATH. The folder we are in does not count.
pub fn find(name: &str, path: &[PathBuf], here: &Path) -> Option<PathBuf> {
    let endings = ["", ".exe", ".cmd", ".bat"];
    let folders: Vec<PathBuf> =
        if name.contains(['/', '\\']) { vec![here.to_owned()] } else { path.to_vec() };
    folders.iter().filter(|folder| folder.is_absolute()).find_map(|folder| {
        endings.iter().map(|ending| folder.join(format!("{name}{ending}"))).find(|file| {
            file.is_file()
                && file
                    .extension()
                    .is_some_and(|e| ["exe", "cmd", "bat"].iter().any(|known| e.eq_ignore_ascii_case(known)))
        })
    })
}

/// Without quotes where none are needed: cmd.exe does not know its own "/c" with them.
fn argument(text: &str) -> String {
    if text.is_empty() || text.contains([' ', '\t', '"']) { quoted(text) } else { text.to_owned() }
}

/// One argument, so that the program reads it back unchanged (the rules of Microsoft's own C library).
fn quoted(text: &str) -> String {
    let mut line = String::from("\"");
    let mut slashes = 0;
    for c in text.chars() {
        if c == '\\' {
            slashes += 1;
        } else {
            if c == '"' {
                line.extend(std::iter::repeat_n('\\', slashes + 1));
            }
            slashes = 0;
        }
        line.push(c);
    }
    line.extend(std::iter::repeat_n('\\', slashes));
    line.push('"');
    line
}

pub fn line(program: &Path, arguments: &[String]) -> Result<String, String> {
    let name = program.display().to_string();
    let script =
        program.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    let write = if script { quoted } else { argument };
    let words: Vec<String> =
        std::iter::once(quoted(&name)).chain(arguments.iter().map(|word| write(word))).collect();
    let words = words.join(" ");
    if words.contains(['\0', '\r', '\n']) {
        return Err("an argument with a line break can't be passed on".into());
    }
    if !script {
        return Ok(words);
    }
    // cmd.exe reads these signs again, also between quotes, and there is no safe way to write them.
    if let Some(sign) = arguments.iter().flat_map(|a| a.chars()).find(|c| "\"%!^&|<>".contains(*c)) {
        return Err(format!("{name} is a script: an argument with {sign} can't be passed on to it"));
    }
    Ok(format!("cmd.exe /d /s /c \"{words}\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_arrive_unchanged() {
        for (given, wanted) in [
            ("a", r#""a""#),
            ("", r#""""#),
            ("two words", r#""two words""#),
            (r#"say "hi""#, r#""say \"hi\"""#),
            (r"C:\folder\", r#""C:\folder\\""#),
            (r#"a\"b"#, r#""a\\\"b""#),
        ] {
            assert_eq!(quoted(given), wanted);
        }
        let run = line(Path::new("x.exe"), &["/c".into(), "exit 7".into(), String::new()]);
        assert_eq!(run.expect("good"), r#""x.exe" /c "exit 7" """#);
    }

    #[test]
    fn a_script_gets_no_signs_that_start_something() {
        let run = |argument: &str| line(Path::new("x.cmd"), &[argument.to_owned()]);
        assert_eq!(run("--version").expect("good"), r#"cmd.exe /d /s /c ""x.cmd" "--version"""#);
        for wrong in ["a&calc", "%PATH%", "\"", "a|b", "a\nb"] {
            assert!(run(wrong).is_err(), "{wrong}");
        }
        assert!(line(Path::new("x.exe"), &["a&b".to_owned()]).is_ok());
    }
}
