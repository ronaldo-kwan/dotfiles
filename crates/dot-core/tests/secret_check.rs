//! The secret check before commits (.githooks/pre-commit), on generated lines: each case
//! stages a few dozen one-line files in a repo of its own and runs the hook once, which names
//! each file it stops. (scripts/test-scripts.sh has its checks on fixed lines.)
//!
//! Bug (6b2ea3c): a token was let through when its line ended in true or false, and so was
//! a real setting: a placeholder anywhere at the end of the line counted as the setting's own.
//! Now tokens always count, and a setting is let through only for its own placeholder value.

mod common;

use common::repo;
use proptest::prelude::*;
use std::process::Command;

/// What a line is, and what the check must do with it.
#[derive(Debug, Clone)]
struct Line {
    text: String,
    stop: bool,
}

fn token() -> impl Strategy<Value = String> {
    prop_oneof![
        "[A-Za-z0-9]{36}".prop_map(|s| format!("ghp_{s}")),
        "[A-Za-z0-9_-]{20,30}".prop_map(|s| format!("sk-proj-{s}")),
        "[0-9A-Z]{16}".prop_map(|s| format!("AKIA{s}")),
        "[A-Za-z0-9_-]{20}".prop_map(|s| format!("glpat-{s}")),
        "[A-Za-z0-9]{34}".prop_map(|s| format!("hf_{s}")),
    ]
}

/// Whatever comes after a value on its line: nothing, or more settings, some ending in
/// what looks like a placeholder.
fn rest_of_line() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just(""),
        Just(", \"debug\": false}"),
        Just(", \"enabled\": true"),
        Just(" # null"),
        Just(", \"x\": \"<placeholder>\""),
        Just(" xxxxxx"),
    ]
}

fn key() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("password"),
        Just("passwd"),
        Just("secret"),
        Just("token"),
        Just("api_key"),
        Just("apiKey"),
        Just("stream-key"),
    ]
}

fn separator() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just(" = "), Just(": "), Just("\": \""), Just("=")]
}

fn line() -> impl Strategy<Value = Line> {
    prop_oneof![
        // A token, wherever it is on the line: always stopped.
        (
            prop_oneof![
                Just(""),
                Just("TOKEN="),
                Just("{\"token\": \""),
                Just("see ")
            ],
            token(),
            rest_of_line()
        )
            .prop_map(|(before, t, after)| Line {
                text: format!("{before}{t}{after}"),
                stop: true,
            }),
        // A setting with a real value: stopped, whatever follows it.
        (key(), separator(), "[a-z0-9]{6,12}", rest_of_line()).prop_map(|(k, sep, v, after)| {
            Line {
                text: format!("{k}{sep}{v}{after}"),
                stop: true,
            }
        }),
        // A setting with its own placeholder: let through.
        (
            key(),
            separator(),
            prop_oneof![
                Just("xxxxxxxx"),
                Just("<your-api-key>"),
                Just("${GITHUB_TOKEN}"),
                Just("@HOME@"),
                Just("true"),
                Just("********"),
            ]
        )
            .prop_map(|(k, sep, v)| Line {
                text: format!("{k}{sep}{v}"),
                stop: false,
            }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 6, failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn tokens_always_count_and_settings_only_skip_their_own_placeholder(
        lines in proptest::collection::vec(line(), 1..40)
    ) {
        let t = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            let ok = Command::new("git").arg("-C").arg(t.path()).args(args).output().unwrap();
            assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
        };
        git(&["init", "-q"]);
        for (i, l) in lines.iter().enumerate() {
            std::fs::write(t.path().join(format!("f{i}.txt")), format!("{}\n", l.text)).unwrap();
        }
        git(&["add", "-A"]);
        let out = Command::new("bash")
            .arg(repo().join(".githooks/pre-commit"))
            .current_dir(t.path())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        for (i, l) in lines.iter().enumerate() {
            let stopped = said.contains(&format!(" f{i}.txt:1 looks like"));
            prop_assert_eq!(stopped, l.stop, "{:?}\n{}", l.text, said);
        }
        prop_assert_eq!(out.status.success(), lines.iter().all(|l| !l.stop), "{}", said);
    }
}
