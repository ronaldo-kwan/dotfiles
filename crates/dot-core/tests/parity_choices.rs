//! The Rust choices against lib.sh's (chosen, chosen_packages), on the same environment and
//! choices file: both must pick the same. (Delete with lib.sh.)

use dot_core::choices::Choices;
use std::path::PathBuf;
use std::process::Command;

const WORDS: &[&str] = &[
    "terminal",
    "desktop",
    "notes",
    "safety",
    "app:code",
    "app:steam",
    "claude-md",
    "pkg:vlc",
    "flatpak:org.gimp.GIMP",
];

fn bash(home: &std::path::Path, only: &str, skip: &str) -> (Vec<String>, Vec<String>) {
    let repo = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo test sets it"))
        .join("../..");
    let out = Command::new("bash")
        .args([
            "-c",
            r#"source "$1/bin/lib.sh"; for w in "${@:2}"; do chosen "$w" && echo "chosen $w"; done; chosen_packages"#,
            "_",
        ])
        .arg(&repo)
        .args(WORDS)
        .env("HOME", home)
        .env("DOTFILES_CHOICES", only)
        .env("DOTFILES_SKIP", skip)
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    let (chosen, packages): (Vec<&str>, Vec<&str>) =
        text.lines().partition(|l| l.starts_with("chosen "));
    (
        chosen
            .iter()
            .map(|l| l["chosen ".len()..].to_owned())
            .collect(),
        packages.iter().map(|l| l.to_string()).collect(),
    )
}

#[test]
fn chosen_and_packages_say_the_same() {
    let file = "# by bootstrap.sh\nterminal app:code\n-app:steam\n-pkg:vlc notes\n";
    let cases: &[(&str, &str, Option<&str>)] = &[
        ("", "", None),
        ("terminal safety", "", None),
        ("", "desktop app:steam", None),
        ("  terminal   app:code ", " ", None),
        ("", "", Some(file)),
        ("desktop", "", Some(file)), // the environment wins over the file
        ("app:code-insiders", "", None),
    ];
    for (only, skip, file) in cases {
        let t = tempfile::tempdir().unwrap();
        if let Some(text) = file {
            std::fs::create_dir_all(t.path().join(".config/dotfiles")).unwrap();
            std::fs::write(t.path().join(".config/dotfiles/choices"), text).unwrap();
        }
        let (chosen, packages) = bash(t.path(), only, skip);
        let c = Choices::from(only, skip, file.map(str::to_owned));
        let rust: Vec<String> = WORDS
            .iter()
            .filter(|w| c.chosen(w))
            .map(|w| w.to_string())
            .collect();
        assert_eq!(rust, chosen, "{only:?} {skip:?} {file:?}");
        assert_eq!(c.packages(), packages, "{only:?} {skip:?} {file:?}");
    }
}
