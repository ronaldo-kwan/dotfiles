//! Claude Code's settings, ~/.claude/settings.json, part of the `claude-md` choice like the
//! linked ~/.claude/CLAUDE.md. Claude Code writes that file itself (its theme, for one), so
//! it isn't linked from the repo: dot push saves the whole file as a snapshot
//! (setup/apps/claude-settings.json, home-folder paths as @HOME@) and dot install puts it
//! back, like the other apps' settings.
//!
//! One setting in it is the owner's rule "no AI credit in commits": `"attribution"`, with
//! `commit` and `pr` empty and no session link. dot install sets it (leaving every other
//! setting as it is), dot check looks for it, and dot uninstall takes it out again.
//! (.githooks/commit-msg stops such a commit in the dotfiles and the vault whatever wrote it.)

use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

/// Its line in the record of what the dotfiles added (added.rs).
pub const ADDED: &str = "claude-attribution";

/// ~/.claude/settings.json.
pub fn settings_file(home: &Path) -> PathBuf {
    home.join(".claude/settings.json")
}

/// The saved copy dot push writes, in a setup folder.
pub const SAVED: &str = "apps/claude-settings.json";

/// The whole file as dot push saves it: keys sorted (so it changes only when a setting
/// does), home-folder paths as @HOME@. None when there's no file, or it isn't a JSON object:
/// the saved copy is then left as it was. (A token in it is stopped at the commit by
/// .githooks/pre-commit: this repo is public.)
pub fn snapshot(file: &Path, home: &Path) -> Option<String> {
    if !file.is_file() {
        return None;
    }
    let text = serde_json::to_string_pretty(&Value::Object(read(file).ok()?)).expect("JSON");
    Some(crate::step::unfill_home(&text, home) + "\n")
}

/// Is it a file of settings: a JSON object (or empty)? dot install puts back only one that is.
pub fn readable(file: &Path) -> bool {
    file.is_file() && read(file).is_ok()
}

/// The settings, or an empty object when the file isn't there yet. A file that's there but
/// isn't a JSON object is an error, so nothing ever writes over settings it couldn't read.
fn read(file: &Path) -> Result<Map<String, Value>, String> {
    let text = match std::fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(e) => return Err(format!("couldn't read {}: {e}", file.display())),
    };
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str(&text) {
        Ok(Value::Object(m)) => Ok(m),
        _ => Err(format!(
            "{} isn't a JSON object; left as it is",
            file.display()
        )),
    }
}

fn write(file: &Path, settings: Map<String, Value>) -> Result<(), String> {
    std::fs::create_dir_all(file.parent().expect("a folder")).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(&Value::Object(settings)).expect("JSON");
    std::fs::write(file, text + "\n").map_err(|e| format!("couldn't write {}: {e}", file.display()))
}

/// Is the credit off: `commit` and `pr` both empty, or `"attribution": false`?
pub fn credit_off(file: &Path) -> bool {
    match read(file).ok().and_then(|m| m.get("attribution").cloned()) {
        Some(Value::Bool(false)) => true,
        Some(Value::Object(a)) => {
            a.get("commit") == Some(&json!("")) && a.get("pr") == Some(&json!(""))
        }
        _ => false,
    }
}

/// Turns the credit off, keeping every other setting (and any other key of `attribution`).
/// True if the file changed. (The keys come out sorted: serde_json keeps them that way.)
pub fn turn_credit_off(file: &Path) -> Result<bool, String> {
    if credit_off(file) {
        return Ok(false);
    }
    let mut settings = read(file)?;
    let attribution = settings.entry("attribution").or_insert_with(|| json!({}));
    if !attribution.is_object() {
        *attribution = json!({});
    }
    let a = attribution.as_object_mut().expect("an object");
    a.insert("commit".into(), json!(""));
    a.insert("pr".into(), json!(""));
    a.insert("sessionUrl".into(), json!(false));
    write(file, settings)?;
    Ok(true)
}

/// Takes out what [`turn_credit_off`] put in (the whole `attribution` if nothing else is left
/// in it), so Claude Code credits itself again; every other setting stays. True if the file
/// changed.
pub fn remove_credit_setting(file: &Path) -> Result<bool, String> {
    let mut settings = read(file)?;
    let Some(Value::Object(a)) = settings.get_mut("attribution") else {
        return Ok(false);
    };
    let before = a.len();
    for (k, v) in [
        ("commit", json!("")),
        ("pr", json!("")),
        ("sessionUrl", json!(false)),
    ] {
        if a.get(k) == Some(&v) {
            a.remove(k);
        }
    }
    if a.len() == before {
        return Ok(false);
    }
    if a.is_empty() {
        settings.remove("attribution");
    }
    write(file, settings)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(t: &tempfile::TempDir, text: Option<&str>) -> PathBuf {
        let f = settings_file(t.path());
        if let Some(text) = text {
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(&f, text).unwrap();
        }
        f
    }
    fn json_of(f: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap()
    }

    mod properties {
        use super::*;
        use proptest::prelude::*;

        fn value() -> impl Strategy<Value = Value> {
            prop_oneof![
                Just(json!(true)),
                Just(json!("")),
                Just(json!("x")),
                Just(json!(3)),
                Just(json!(null)),
                Just(json!({"a": [1, 2]})),
            ]
        }
        /// Settings as Claude Code may have them: other keys, and maybe an `attribution`
        /// with keys of its own but none of the three dot sets.
        fn settings() -> impl Strategy<Value = Map<String, Value>> {
            (
                proptest::collection::btree_map("[a-zA-Z]{1,8}", value(), 0..5),
                proptest::option::of(proptest::collection::btree_map(
                    "(model|other|x[a-z]{0,3})",
                    value(),
                    1..3,
                )),
            )
                .prop_map(|(others, attribution)| {
                    let mut m: Map<String, Value> = others
                        .into_iter()
                        .filter(|(k, _)| k != "attribution")
                        .collect();
                    if let Some(a) = attribution {
                        m.insert("attribution".into(), Value::Object(a.into_iter().collect()));
                    }
                    m
                })
        }

        proptest! {
            #![proptest_config(crate::cases(128))]
            /// dot install turns the credit off and changes nothing else; dot uninstall
            /// takes out what it put in and changes nothing else: one undoes the other.
            #[test]
            fn turning_the_credit_off_is_undone_and_leaves_the_rest(x in settings()) {
                let t = tempfile::tempdir().unwrap();
                let f = file(&t, Some(&serde_json::to_string(&Value::Object(x.clone())).unwrap()));
                prop_assert_eq!(turn_credit_off(&f), Ok(true));
                prop_assert!(credit_off(&f));
                let on = json_of(&f);
                for (k, v) in &x {
                    if k == "attribution" {
                        for (ak, av) in v.as_object().unwrap() {
                            prop_assert_eq!(&on["attribution"][ak], av);
                        }
                    } else {
                        prop_assert_eq!(&on[k], v);
                    }
                }
                prop_assert_eq!(turn_credit_off(&f), Ok(false)); // already off: left alone
                prop_assert_eq!(remove_credit_setting(&f), Ok(true));
                prop_assert_eq!(json_of(&f), Value::Object(x));
                prop_assert_eq!(remove_credit_setting(&f), Ok(false));
            }
        }
    }

    #[test]
    fn turns_it_off_in_a_new_file() {
        let t = tempfile::tempdir().unwrap();
        let f = file(&t, None);
        assert!(!credit_off(&f));
        assert!(turn_credit_off(&f).unwrap());
        assert!(credit_off(&f));
        assert_eq!(
            json_of(&f),
            json!({"attribution": {"commit": "", "pr": "", "sessionUrl": false}})
        );
        assert!(
            !turn_credit_off(&f).unwrap(),
            "a second time changes nothing"
        );
    }

    #[test]
    fn keeps_every_other_setting() {
        let t = tempfile::tempdir().unwrap();
        let f = file(
            &t,
            Some(
                r#"{"theme": "dark", "permissions": {"allow": ["Bash(ls)"]}, "attribution": {"commit": "Made by me", "extra": 1}}"#,
            ),
        );
        assert!(turn_credit_off(&f).unwrap());
        assert_eq!(
            json_of(&f),
            json!({"theme": "dark", "permissions": {"allow": ["Bash(ls)"]},
                   "attribution": {"commit": "", "pr": "", "sessionUrl": false, "extra": 1}})
        );
    }

    #[test]
    fn never_writes_over_a_file_it_cant_read() {
        let t = tempfile::tempdir().unwrap();
        for bad in ["{not json", "[1, 2]", "\"text\""] {
            let f = file(&t, Some(bad));
            assert!(turn_credit_off(&f).is_err(), "{bad}");
            assert!(remove_credit_setting(&f).is_err(), "{bad}");
            assert_eq!(std::fs::read_to_string(&f).unwrap(), bad);
            assert!(!credit_off(&f));
        }
    }

    #[test]
    fn false_counts_as_off() {
        let t = tempfile::tempdir().unwrap();
        let f = file(&t, Some(r#"{"attribution": false}"#));
        assert!(credit_off(&f));
        assert!(!turn_credit_off(&f).unwrap());
    }

    #[test]
    fn half_off_is_not_off() {
        let t = tempfile::tempdir().unwrap();
        let f = file(&t, Some(r#"{"attribution": {"commit": ""}}"#));
        assert!(!credit_off(&f));
    }

    #[test]
    fn the_saved_copy_is_the_whole_file_sorted_with_home_as_a_placeholder() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path();
        let f = file(
            &t,
            Some(&format!(
                r#"{{"theme": "dark", "statusLine": {{"command": "{}/bin/line"}}, "attribution": {{"commit": ""}}}}"#,
                home.display()
            )),
        );
        let saved = snapshot(&f, home).unwrap();
        assert_eq!(
            saved,
            "{\n  \"attribution\": {\n    \"commit\": \"\"\n  },\n  \"statusLine\": {\n    \"command\": \"@HOME@/bin/line\"\n  },\n  \"theme\": \"dark\"\n}\n"
        );
        assert!(readable(&f));
        // Only the whole home folder: a folder beside it (/home/me2 next to /home/me) stays.
        let beside = format!("{}2/x", home.display());
        let f = file(&t, Some(&format!(r#"{{"x": "{beside}"}}"#)));
        assert!(snapshot(&f, home).unwrap().contains(&beside));
        for bad in ["{not json", "[1, 2]"] {
            let f = file(&t, Some(bad));
            assert_eq!(snapshot(&f, home), None, "{bad}");
            assert!(!readable(&f), "{bad}");
        }
        let gone = settings_file(&home.join("nobody"));
        assert_eq!(snapshot(&gone, home), None);
        assert!(!readable(&gone));
    }

    #[test]
    fn uninstall_takes_out_only_what_install_put_in() {
        let t = tempfile::tempdir().unwrap();
        let f = file(&t, Some(r#"{"theme": "dark"}"#));
        turn_credit_off(&f).unwrap();
        assert!(remove_credit_setting(&f).unwrap());
        assert_eq!(json_of(&f), json!({"theme": "dark"}));
        assert!(
            !remove_credit_setting(&f).unwrap(),
            "nothing left to take out"
        );

        let f = file(
            &t,
            Some(r#"{"attribution": {"commit": "", "pr": "Mine", "extra": 1}}"#),
        );
        assert!(remove_credit_setting(&f).unwrap());
        assert_eq!(
            json_of(&f),
            json!({"attribution": {"pr": "Mine", "extra": 1}})
        );
    }
}
