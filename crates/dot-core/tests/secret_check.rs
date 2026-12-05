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

/// Every kind of token the hook knows (.githooks/pre-commit's `tokens`), and private keys.
/// Bug (6b2ea3c, 32ae31b): OpenAI's sk-proj-/sk-svcacct-/sk-admin- keys and Google's ya29.
/// and 1// sign-ins went through, as other formats than the ones checked.
fn token() -> impl Strategy<Value = String> {
    prop_oneof![
        ("[pousr]", "[A-Za-z0-9]{36}").prop_map(|(k, s)| format!("gh{k}_{s}")),
        "[A-Za-z0-9_]{22,40}".prop_map(|s| format!("github_pat_{s}")),
        "[A-Za-z0-9_-]{20,40}".prop_map(|s| format!("sk-ant-{s}")),
        "[A-Za-z0-9]{32,48}".prop_map(|s| format!("sk-{s}")),
        ("proj|svcacct|admin", "[A-Za-z0-9_-]{20,30}").prop_map(|(k, s)| format!("sk-{k}-{s}")),
        "[A-Za-z0-9_-]{20,40}".prop_map(|s| format!("ya29.{s}")),
        "[A-Za-z0-9_-]{30,40}".prop_map(|s| format!("1//{s}")),
        ("[sr]", "[A-Za-z0-9]{24,32}").prop_map(|(k, s)| format!("{k}k_live_{s}")),
        "[A-Za-z0-9]{36}".prop_map(|s| format!("npm_{s}")),
        "[A-Za-z0-9]{34}".prop_map(|s| format!("hf_{s}")),
        "[0-9A-Z]{16}".prop_map(|s| format!("AKIA{s}")),
        "[0-9A-Za-z_-]{35}".prop_map(|s| format!("AIza{s}")),
        ("[abprs]", "[A-Za-z0-9-]{10,20}").prop_map(|(k, s)| format!("xox{k}-{s}")),
        "[A-Za-z0-9_-]{20}".prop_map(|s| format!("glpat-{s}")),
        "(RSA |EC |OPENSSH )?".prop_map(|k| format!("-----BEGIN {k}PRIVATE KEY-----")),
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

/// What a file is called: a kind that holds keys or sign-ins, or an ordinary one.
fn name() -> impl Strategy<Value = (String, bool)> {
    prop_oneof![
        prop_oneof![
            Just(".env"),
            Just(".env.local"),
            Just("server.pem"),
            Just("tls.key"),
            Just("id_rsa"),
            Just("id_ed25519.pub"),
            Just(".netrc"),
            Just(".git-credentials"),
            Just("Cookies"),
            Just("logins.json"),
            Just("hosts.yml"),
            Just("rclone.conf"),
            Just("credentials.json"),
            Just(".npmrc"),
            Just(".pypirc"),
            Just(".pgpass"),
            Just("work.ovpn"),
        ]
        .prop_map(|n| (n.to_owned(), true)),
        prop_oneof![
            Just("notes.md"),
            Just("rclone.md"),
            Just("env.txt"),
            Just("keys.txt"),
            Just("credentials.md"),
            Just("ovpn.txt"),
        ]
        .prop_map(|n| (n.to_owned(), false)),
    ]
}

/// A file committed before the check was there (or with --no-verify), then renamed.
#[derive(Debug, Clone)]
struct Moved {
    from: String,
    to: (String, bool),
    folder: &'static str,
    inside: Option<String>,
}

fn moved() -> impl Strategy<Value = Moved> {
    (
        "[a-z]{1,6}\\.txt",
        name(),
        prop_oneof![Just(""), Just("sub/"), Just("a/b/")],
        proptest::option::of(token()),
    )
        .prop_map(|(from, to, folder, token)| Moved {
            from,
            to,
            folder,
            inside: token,
        })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 6, failure_persistence: None, ..ProptestConfig::default() })]
    /// Bug (95b736a, 32ae31b): a renamed file wasn't checked (git showed it as moved, with no
    /// lines added), and rclone.conf, credentials.json and other sign-in files went through by
    /// name. Invariant: a file being committed under a new name is stopped exactly when its
    /// new name is a kind that holds keys or sign-ins, in any folder, or it has a token in
    /// it.
    #[test]
    fn a_renamed_file_is_checked_by_name_and_by_whats_in_it(
        files in proptest::collection::vec(moved(), 1..12)
    ) {
        let t = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            let ok = Command::new("git")
                .arg("-C").arg(t.path())
                .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"])
                .args(args)
                .output()
                .unwrap();
            assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
        };
        git(&["init", "-q"]);
        for (i, f) in files.iter().enumerate() {
            let text = f.inside.as_deref().unwrap_or("nothing secret here");
            std::fs::write(t.path().join(format!("{i}-{}", f.from)), format!("{text}\n")).unwrap();
        }
        git(&["add", "-A"]);
        git(&["commit", "-q", "--no-verify", "-m", "before the check"]);
        let mut to_paths = Vec::new();
        for (i, f) in files.iter().enumerate() {
            let to = format!("{}{i}/{}", f.folder, f.to.0);
            std::fs::create_dir_all(t.path().join(&to).parent().unwrap()).unwrap();
            git(&["mv", &format!("{i}-{}", f.from), &to]);
            to_paths.push(to);
        }
        let out = Command::new("bash")
            .arg(repo().join(".githooks/pre-commit"))
            .current_dir(t.path())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        for (f, to) in files.iter().zip(&to_paths) {
            let by_name = said.contains(&format!("{to}: this kind of file holds keys or sign-ins"));
            let by_line = said.contains(&format!("{to}:1 looks like"));
            prop_assert_eq!(by_name, f.to.1, "{:?}\n{}", f, said);
            prop_assert_eq!(by_line, f.inside.is_some(), "{:?}\n{}", f, said);
        }
        let stop = files.iter().any(|f| f.to.1 || f.inside.is_some());
        prop_assert_eq!(out.status.success(), !stop, "{}", said);
    }
}
