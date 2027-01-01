//! Shared code never uses Ubuntu code: everything in src/ but ubuntu/, os/ and lib.rs, without
//! its tests and comment lines.

use std::path::{Path, PathBuf};

/// The Ubuntu modules, which shared code may not use.
const UBUNTU: &[&str] = &[
    "applist",
    "apps",
    "brave",
    "check",
    "details",
    "fresh",
    "install",
    "links",
    "push",
    "root",
    "snapshot",
    "storyteller",
    "typography",
    "upgrade",
];
/// Ubuntu's tools, which shared code may not run. (It may name them: plain.rs lists some as
/// words Plain mode never shows.)
const TOOLS: &[&str] = &[
    "apt-get",
    "dpkg",
    "dpkg-query",
    "flatpak",
    "snap",
    "gsettings",
    "dconf",
    "systemctl",
    "gnome-extensions",
    "pkexec",
    "sudo",
];
/// Files not separated yet. Each task takes its own out, and Task 7 leaves it empty.
const NOT_YET: &[&str] = &[];

#[test]
fn shared_code_uses_nothing_of_ubuntus() {
    let mut found = Vec::new();
    for (name, text) in shared_files() {
        if !NOT_YET.contains(&name.as_str()) {
            found.extend(uses(&text).iter().map(|what| format!("{name}: {what}")));
        }
    }
    assert_eq!(found, Vec::<String>::new());
}

#[test]
fn nothing_is_excused_for_no_reason() {
    let files = shared_files();
    for excused in NOT_YET {
        let text = files.iter().find(|(name, _)| name == excused);
        assert!(
            text.is_some_and(|(_, text)| !uses(text).is_empty()),
            "{excused} no longer needs to be in NOT_YET"
        );
    }
}

#[test]
fn the_search_sees_each_kind_of_use() {
    for (text, what) in [
        ("use crate::apps;", "crate::apps"),
        ("let x = crate::check::by_hand(p);", "crate::check"),
        ("use crate::ubuntu::apps;", "crate::ubuntu"),
        ("use crate::{apps, git};", "crate::apps"),
        (
            "use crate::{\n    git,\n    // one, {\n    snapshot,\n};",
            "crate::snapshot",
        ),
        ("use crate::{ui::{self, Ui}, root::Root};", "crate::root"),
        ("use std::os::unix::fs::MetadataExt;", "std::os::unix"),
        ("Command::new(\"apt-get\")", "apt-get"),
        ("ctx.run(cmd(\n    \"snap\",\n    &[],\n));", "snap"),
        ("step::output(\"dpkg-query\", &[])", "dpkg-query"),
        ("if have(\"flatpak\") {", "flatpak"),
        ("works(\"sudo\", &[\"-n\"])", "sudo"),
        ("#[cfg(test)]\nfn f() {}\nuse crate::links;", "crate::links"),
        (
            concat!("#[cfg(test)]\nmod test_support;", "\nuse crate::apps;"),
            "crate::apps",
        ),
        (
            "#[cfg(test)]\nmod helpers {\n    fn f() {}\n}\nfn g() {\n    crate::apps::x();\n}",
            "crate::apps",
        ),
        ("use std::os::{unix::fs::PermissionsExt};", "std::os::unix"),
        ("use std::{fs, os::unix::fs::MetadataExt};", "std::os::unix"),
    ] {
        assert_eq!(uses(text), [what], "{text}");
    }
    for text in [
        "use crate::{applied, app, git};",
        "use crate::applied::Applied;",
        "use crate::window::{apps, details};",
        "use crate::{window::apps, git};",
        "// crate::apps says why",
        "    /// have(\"flatpak\")",
        "const WORDS: &[&str] = &[\"flatpak\"];",
        "ctx.output_of(command); cmd(\"flatpak-spawn\", &[]); shave(\"snap\");",
        "fn f() {}\n#[cfg(test)]\nmod tests {\n    use crate::apps;\n}",
    ] {
        assert_eq!(uses(text), Vec::<String>::new(), "{text}");
    }
}

/// What the window says, counts and sorts is in src/window/, so its own crate holds widgets:
/// a function at the top of one of its files has GTK in its signature, or is about the
/// running app itself. Only functions at the top of a file are checked, not methods or the
/// text inside widget functions. (style.rs is GTK's look switch.)
#[test]
fn the_window_keeps_only_widgets() {
    let forms = "pub(super) fn a() {}\nconst fn b() {}\nasync fn c() {}\n";
    assert_eq!(without_widgets(forms), ["a", "b", "c"]);
    let gui = manifest_dir().join("../dot-gui/src");
    let mut left = Vec::new();
    for entry in std::fs::read_dir(gui).unwrap() {
        let path = entry.unwrap().path();
        if path.file_name().is_some_and(|name| name != "style.rs") {
            let text = std::fs::read_to_string(&path).unwrap();
            left.extend(without_widgets(&text).into_iter().map(str::to_owned));
        }
    }
    left.sort();
    assert_eq!(
        left,
        [
            "app_program",
            "look_again",
            "restart",
            "run",
            "this_app",
            "wait_status"
        ]
    );
}

/// The functions at the top of a file whose signature names nothing of the window's toolkit.
fn without_widgets(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let rest = &text[at..];
        at += line.len();
        let rest = ["pub ", "pub(crate) ", "pub(super) "]
            .iter()
            .find_map(|seen_by| rest.strip_prefix(seen_by))
            .unwrap_or(rest);
        let rest = ["const ", "async "]
            .iter()
            .find_map(|kind| rest.strip_prefix(kind))
            .unwrap_or(rest);
        let Some(rest) = rest.strip_prefix("fn ") else {
            continue;
        };
        let signature = rest.split('{').next().unwrap_or_default();
        if !["gtk::", "adw::", "glib::", "gio::", "Ui", "Pick"]
            .iter()
            .any(|of| signature.contains(of))
        {
            found.push(word(rest));
        }
    }
    found
}

/// This crate's folder.
fn manifest_dir() -> PathBuf {
    // CARGO_MANIFEST_DIR as the test runs (see crates/dot/tests/safe_env.rs).
    PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo test sets it"))
}

/// Each shared file's name under src/, and its text.
fn shared_files() -> Vec<(String, String)> {
    let src = manifest_dir().join("src");
    let mut files = Vec::new();
    read(&src, &src, &mut files);
    files.sort();
    assert!(files.iter().any(|(name, _)| name == "step.rs"));
    files
}

fn read(src: &Path, dir: &Path, files: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.strip_prefix(src).unwrap().to_str().unwrap().to_owned();
        if path.is_dir() {
            if name != "ubuntu" && name != "os" {
                read(src, &path, files);
            }
        } else if name.ends_with(".rs") && name != "lib.rs" {
            files.push((name, std::fs::read_to_string(&path).unwrap()));
        }
    }
}

/// What a file's text uses of Ubuntu's, each once: "crate::apps", "std::os::unix", "flatpak".
fn uses(text: &str) -> Vec<String> {
    let code: String = text
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .map(|line| format!("{line}\n"))
        .collect();
    let code = code
        .split("#[cfg(test)]\nmod tests {")
        .next()
        .unwrap_or_default();
    let mut found: Vec<String> = modules(code)
        .into_iter()
        .filter(|m| *m == "ubuntu" || UBUNTU.contains(m))
        .map(|m| format!("crate::{m}"))
        .collect();
    let unix = after(code, "std::").flat_map(items).any(|item| {
        item.strip_prefix("os::")
            .is_some_and(|os| items(os).into_iter().any(|m| word(m) == "unix"))
    });
    if unix {
        found.push("std::os::unix".into());
    }
    for call in ["Command::new", "cmd", "output", "have", "works"] {
        for rest in after(code, call) {
            let program = rest
                .strip_prefix('(')
                .and_then(|r| r.trim_start().strip_prefix('"'))
                .and_then(|r| r.split('"').next());
            if let Some(program) = program.filter(|p| TOOLS.contains(p)) {
                found.push(program.into());
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

/// The names used straight from the crate: crate::a, and each of crate::{b, c::{d}}.
fn modules(code: &str) -> Vec<&str> {
    after(code, "crate::").flat_map(items).map(word).collect()
}

/// What a path goes on with, just after a "::": the text itself, or each item of a {…} group
/// (each starting at its name, and running to the end of the file).
fn items(rest: &str) -> Vec<&str> {
    let Some(group) = rest.strip_prefix('{') else {
        return vec![rest];
    };
    let mut items = Vec::new();
    let (mut depth, mut starts, mut i) = (0, true, 0);
    while let Some(c) = group[i..].chars().next() {
        let here = &group[i..];
        let mut step = c.len_utf8();
        if here.starts_with("//") {
            step = here.find('\n').unwrap_or(here.len());
        } else if c == '{' {
            depth += 1;
        } else if c == '}' {
            if depth == 0 {
                break;
            }
            depth -= 1;
        } else if c == ',' {
            starts = depth == 0;
        } else if starts && !word(here).is_empty() {
            items.push(here);
            step = word(here).len();
            starts = false;
        }
        i += step;
    }
    items
}

/// What follows each place `name` stands, not as the end of a longer name.
fn after<'a>(code: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> {
    code.match_indices(name)
        .filter(|(at, _)| !code[..*at].ends_with(|c: char| c.is_alphanumeric() || c == '_'))
        .map(move |(at, _)| &code[at + name.len()..])
}

/// The identifier a text starts with.
fn word(text: &str) -> &str {
    let end = text.find(|c: char| !c.is_alphanumeric() && c != '_');
    &text[..end.unwrap_or(text.len())]
}
