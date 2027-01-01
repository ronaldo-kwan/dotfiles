//! The window's modes, words and messages, and what each page says, counts and sorts, without
//! its toolkit, so a window drawn with any of them says the same.

pub mod apps;
pub mod command;
pub mod details;
pub mod fixing;
pub mod health;
pub mod messages;
pub mod mode;
pub mod overview;
pub mod progress;
pub mod saving;
pub mod search;
pub mod words;

#[cfg(test)]
mod tests {
    use super::{mode::Mode, words};

    #[test]
    fn the_windows_words_need_no_toolkit() {
        // CARGO_MANIFEST_DIR as the test runs (see crates/dot/tests/safe_env.rs).
        let dir = std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo test sets it");
        let manifest =
            std::fs::read_to_string(std::path::Path::new(&dir).join("Cargo.toml")).unwrap();
        for toolkit in ["gtk", "adw", "slint", "vte"] {
            assert!(!manifest.contains(toolkit), "{toolkit}");
        }
        assert_eq!(
            words::command_title("Save to GitHub", Mode::Plain),
            "Save to GitHub"
        );
    }
}
