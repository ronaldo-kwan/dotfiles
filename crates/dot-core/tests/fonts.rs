//! The fonts step: its pins are lib.sh's (so dot check, which still reads lib.sh's, agrees),
//! and a pinned download is only used when its checksum matches. Local file:// downloads,
//! so no network.

use dot_core::choices::Choices;
use dot_core::fonts;
use dot_core::paths::Paths;
use dot_core::step::Ctx;
use dot_core::ui::{Outcome, Recorder};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The repo this test runs in. (CARGO_MANIFEST_DIR as the test runs, not env!: a test binary
/// cargo reuses for another copy of the repo, like the checks before a push make, would look
/// in that copy, maybe gone by then.)
fn repo() -> PathBuf {
    PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo test sets it")).join("../..")
}

fn lib_sh(expr: &str) -> String {
    let out = Command::new("bash")
        .args(["-c", &format!(r#"source "$1/bin/lib.sh"; {expr}"#), "_"])
        .arg(repo())
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap().trim_end().to_owned()
}

#[test]
fn the_pins_are_lib_shs() {
    assert_eq!(
        lib_sh(r#"echo "$NERD_FONT_VERSION""#),
        fonts::NERD_FONT_VERSION
    );
    assert_eq!(lib_sh(r#"echo "$NERD_FONT_URL""#), fonts::nerd_font_url());
    assert_eq!(
        lib_sh(r#"echo "$NERD_FONT_SHA256""#),
        fonts::NERD_FONT_SHA256
    );
    assert_eq!(lib_sh(r#"echo "$ROBOTO_MONO_URL""#), fonts::ROBOTO_MONO_URL);
    let files: Vec<String> = fonts::ROBOTO_MONO_FILES
        .iter()
        .map(|(f, s)| format!("{f}|{s}"))
        .collect();
    assert_eq!(
        lib_sh(r#"printf '%s\n' "${ROBOTO_MONO_FILES[@]}""#),
        files.join("\n")
    );
}

fn ctx_in<'a>(paths: &'a Paths, choices: &'a Choices, ui: &'a Recorder) -> Ctx<'a> {
    Ctx {
        paths,
        choices,
        ui,
        dry_run: false,
    }
}

fn paths(home: &Path) -> Paths {
    Paths {
        home: home.into(),
        dotfiles: repo(),
        vault: home.join("v"),
    }
}

#[test]
fn a_download_is_kept_only_when_its_checksum_matches() {
    let t = tempfile::tempdir().unwrap();
    let file = t.path().join("font.ttf");
    std::fs::write(&file, "the font").unwrap();
    let sum = fonts::sha256_of(&file).unwrap();
    let url = format!("file://{}", file.display());
    let (p, c, ui) = (paths(t.path()), Choices::default(), Recorder::default());
    let ctx = ctx_in(&p, &c, &ui);

    let good = t.path().join("good.ttf");
    assert_eq!(
        fonts::fetch_checked(&ctx, &url, &sum, &good, "Downloading"),
        Ok(())
    );
    assert_eq!(std::fs::read_to_string(&good).unwrap(), "the font");

    let bad = t.path().join("bad.ttf");
    let wrong = "0".repeat(64);
    let err = fonts::fetch_checked(&ctx, &url, &wrong, &bad, "Downloading").unwrap_err();
    assert_eq!(
        err,
        "font.ttf: not the expected file (its checksum differs), so it isn't used"
    );
    assert!(!bad.exists());
    assert!(!t.path().join("bad.ttf.part").exists());

    let missing = format!("file://{}/nope", t.path().display());
    assert!(fonts::fetch_checked(&ctx, &missing, &sum, &bad, "Downloading").is_err());
}

#[test]
fn not_chosen_is_skipped() {
    let t = tempfile::tempdir().unwrap();
    let (p, ui) = (paths(t.path()), Recorder::default());
    let c = Choices::from("notes safety", "", None);
    assert_eq!(
        fonts::install_fonts(&ctx_in(&p, &c, &ui)),
        Outcome::Skipped("not chosen".into())
    );
}

/// The real pinned downloads, in a dry run (downloaded and checked, nothing installed):
/// a maker moving or changing a file shows up here. Needs the network, so not in the
/// normal tests: cargo test -p dot-core --test fonts -- --ignored
#[test]
#[ignore]
fn the_real_downloads_still_match_their_pins() {
    let t = tempfile::tempdir().unwrap();
    let (p, c, ui) = (paths(t.path()), Choices::default(), Recorder::default());
    let ctx = Ctx {
        dry_run: true,
        ..ctx_in(&p, &c, &ui)
    };
    assert_eq!(
        fonts::install_fonts(&ctx),
        Outcome::Done,
        "{:?}",
        ui.events()
    );
    assert!(!fonts::nerd_font_dir(t.path()).exists()); // nothing installed
}
