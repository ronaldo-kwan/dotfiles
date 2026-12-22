//! The config links, on this repo's real home/ folder, into a home folder with things
//! already in the way (a file of yours, a file with an .orig already, a broken link, a link
//! already right): what GNU stow (`--no-folding`) made for install.sh before, so computers
//! set up then keep their links as they are. (It was checked against stow itself until
//! install.sh went.)

mod common;

use common::repo;
use dot_core::choices::Choices;
use dot_core::links;
use dot_core::paths::Paths;
use dot_core::step::Ctx;
use dot_core::ui::{Outcome, Recorder};
use std::collections::BTreeMap;
use std::os::unix::fs::symlink;
use std::path::Path;

/// A home folder with things in the way, the same each time.
fn home_with_things_in_the_way(home: &Path) {
    std::fs::create_dir_all(home.join(".config/bat")).unwrap();
    std::fs::write(home.join(".bashrc"), "mine\n").unwrap(); // kept as .bashrc.orig
    std::fs::write(home.join(".gitconfig"), "mine\n").unwrap(); // .orig taken: .orig.<date>
    std::fs::write(home.join(".gitconfig.orig"), "older\n").unwrap();
    symlink("/nonexistent/config", home.join(".config/bat/config")).unwrap(); // broken
    let starship = repo().join("home/starship/.config/starship.toml");
    std::fs::create_dir_all(home.join(".config")).unwrap();
    symlink(
        links::relative(&home.join(".config"), &starship),
        home.join(".config/starship.toml"),
    )
    .unwrap(); // right already
}

/// Everything in a home folder except bat's cache: path → "link <target>" or "file <text>"
/// (with the date in a second backup's name taken out: the two runs aren't the same second).
fn tree(home: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![home.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let p = e.path();
            let rel = p.strip_prefix(home).unwrap().to_string_lossy().into_owned();
            if rel == ".cache" {
                continue;
            }
            let rel = match rel.find(".orig.") {
                Some(i) => format!("{}.orig.<date>", &rel[..i]),
                None => rel,
            };
            let kind = e.file_type().unwrap();
            if kind.is_symlink() {
                out.insert(
                    rel,
                    format!("link {}", std::fs::read_link(&p).unwrap().display()),
                );
            } else if kind.is_dir() {
                out.insert(rel, "dir".into());
                stack.push(p);
            } else {
                out.insert(
                    rel,
                    format!("file {}", std::fs::read_to_string(&p).unwrap()),
                );
            }
        }
    }
    out
}

fn with_rust(home: &Path, choices: &str) -> Outcome {
    let paths = Paths {
        home: home.to_path_buf(),
        dotfiles: repo(),
        vault: home.join("Documents/Obsidian Vault"),
    };
    let ui = Recorder::default();
    let ctx = Ctx {
        paths: &paths,
        choices: &Choices::from(choices, "", None),
        ui: &ui,
        dry_run: false,
    };
    links::link_configs(&ctx)
}

/// Links into a home folder with things in the way, checks what it made, then runs again.
fn links_as_stow_did(choices: &str) {
    let t = tempfile::tempdir().unwrap();
    let home = t.path();
    home_with_things_in_the_way(home);
    let before = tree(home);
    assert_eq!(with_rust(home, choices), Outcome::Done);
    let linked = tree(home);

    let chosen = Choices::from(choices, "", None).packages();
    let files = links::config_files(&repo().join("home"), &chosen);
    assert!(files.len() >= 3);
    for f in &files {
        let at = home.join(&f.rel);
        // A relative link, one per file, to the file in the repo.
        let target =
            std::fs::read_link(&at).unwrap_or_else(|_| panic!("no link for {}", f.rel.display()));
        assert!(
            target.is_relative(),
            "{}: {}",
            f.rel.display(),
            target.display()
        );
        assert_eq!(
            std::fs::canonicalize(&at).unwrap(),
            std::fs::canonicalize(&f.source).unwrap()
        );
        // Never a link to a whole folder (stow --no-folding): every folder on the way is real.
        let mut dir = at.parent().unwrap();
        while dir != home {
            assert!(
                !std::fs::symlink_metadata(dir)
                    .unwrap()
                    .file_type()
                    .is_symlink(),
                "{} is a link",
                dir.display()
            );
            dir = dir.parent().unwrap();
        }
    }
    // Nothing for what wasn't chosen (but what was there before stays).
    let all = Choices::from("", "", None).packages();
    let unchosen: Vec<&str> = all.into_iter().filter(|p| !chosen.contains(p)).collect();
    for f in links::config_files(&repo().join("home"), &unchosen) {
        let rel = f.rel.to_string_lossy().into_owned();
        assert!(
            linked.get(&rel) == before.get(&rel)
                || !linked.get(&rel).is_some_and(|l| l.starts_with("link ")),
            "not chosen, but linked: {rel}"
        );
    }
    // What was in the way: yours kept as .orig, or with an .orig there already, .orig.<date>.
    if chosen.contains(&"bash") {
        assert_eq!(linked[".bashrc.orig"], "file mine\n");
    } else {
        assert_eq!(linked[".bashrc"], "file mine\n");
    }
    assert_eq!(linked[".gitconfig.orig"], "file older\n");
    assert_eq!(linked[".gitconfig.orig.<date>"], "file mine\n");
    // The broken link: replaced by the real one (checked above), or, bat not chosen, left
    // alone.
    if !chosen.contains(&"bat") {
        assert_eq!(linked[".config/bat/config"], "link /nonexistent/config");
    }
    // The link that was right already is the same link.
    if chosen.contains(&"starship") {
        assert_eq!(
            linked[".config/starship.toml"],
            format!(
                "link {}",
                links::relative(
                    &home.join(".config"),
                    &repo().join("home/starship/.config/starship.toml")
                )
                .display()
            )
        );
    }

    // And again, on what it made: nothing changes (safe to run twice).
    assert_eq!(with_rust(home, choices), Outcome::Done);
    assert_eq!(tree(home), linked);
}

#[test]
fn everything_chosen_links_every_file() {
    links_as_stow_did("");
}

#[test]
fn only_what_was_chosen_is_linked() {
    links_as_stow_did("safety desktop");
}

mod any_home {
    use super::*;
    use proptest::prelude::*;

    /// What's at a config file's place before dot install.
    #[derive(Debug, Clone)]
    enum There {
        Nothing,
        /// A file of yours, and whether an older .orig of it is there too.
        Yours(bool),
        Broken,
        /// A link to the repo's file: relative as dot install writes it, or absolute.
        Right(bool),
        /// A link to a file that isn't the repo's.
        Elsewhere,
    }

    fn there() -> impl Strategy<Value = There> {
        prop_oneof![
            Just(There::Nothing),
            any::<bool>().prop_map(There::Yours),
            Just(There::Broken),
            any::<bool>().prop_map(There::Right),
            Just(There::Elsewhere),
        ]
    }

    const FILES: [&str; 4] = [
        ".bashrc",
        ".gitconfig",
        ".config/starship.toml",
        ".config/ghostty/config",
    ];

    proptest! {
        #![proptest_config(ProptestConfig { cases: 48, failure_persistence: None, ..ProptestConfig::default() })]
        /// Bug (3f06e59): links left broken when the repo's folders moved stopped the new
        /// ones. Invariant, from any home folder (with ~/.config a folder, or a link to one
        /// elsewhere): every config file becomes a link that leads to its file in the repo,
        /// except one in the way that links somewhere else (left as it is, and the step says
        /// so). A file of yours is kept, as .orig or beside an older .orig, and a second
        /// run changes nothing. Counterexample (before): with ~/.config a link, the links in
        /// it were written relative to where it seems to be, and led nowhere.
        #[test]
        fn every_config_file_leads_to_the_repo(
            states in proptest::collection::vec(there(), FILES.len()),
            config_is_a_link in any::<bool>(),
        ) {
            let t = tempfile::tempdir().unwrap();
            let home = t.path().join("home");
            std::fs::create_dir_all(&home).unwrap();
            if config_is_a_link {
                // Deeper than ~/.config, so climbing from the one isn't climbing from the other.
                let real = t.path().join("elsewhere/deeper/config");
                std::fs::create_dir_all(&real).unwrap();
                symlink(&real, home.join(".config")).unwrap();
            }
            let other = t.path().join("other-file");
            std::fs::write(&other, "not the repo's\n").unwrap();
            let all = links::config_files(&repo().join("home"), &Choices::from("", "", None).packages());
            let source = |rel: &str| all.iter().find(|f| f.rel == Path::new(rel)).unwrap().source.clone();
            for (rel, state) in FILES.iter().zip(&states) {
                let at = home.join(rel);
                std::fs::create_dir_all(at.parent().unwrap()).unwrap();
                match state {
                    There::Nothing => {}
                    There::Yours(older) => {
                        std::fs::write(&at, format!("mine: {rel}\n")).unwrap();
                        if *older {
                            std::fs::write(format!("{}.orig", at.display()), "older\n").unwrap();
                        }
                    }
                    There::Broken => symlink("/nonexistent/x", &at).unwrap(),
                    There::Right(true) => symlink(source(rel), &at).unwrap(),
                    There::Right(false) => {
                        let dir = std::fs::canonicalize(at.parent().unwrap()).unwrap();
                        symlink(links::relative(&dir, &source(rel)), &at).unwrap();
                    }
                    There::Elsewhere => symlink(&other, &at).unwrap(),
                }
            }
            let elsewhere = states.iter().any(|s| matches!(s, There::Elsewhere));
            let outcome = with_rust(&home, "");
            prop_assert_eq!(matches!(outcome, Outcome::Failed(_)), elsewhere, "{:?}", outcome);
            for (rel, state) in FILES.iter().zip(&states) {
                let at = home.join(rel);
                let leads_to = std::fs::canonicalize(&at).ok();
                if matches!(state, There::Elsewhere) {
                    prop_assert_eq!(leads_to, std::fs::canonicalize(&other).ok(), "{}", rel);
                    continue;
                }
                prop_assert_eq!(leads_to, std::fs::canonicalize(source(rel)).ok(), "{}", rel);
                if let There::Yours(older) = state {
                    let kept = std::fs::read_dir(at.parent().unwrap()).unwrap().flatten()
                        .filter(|e| e.file_name().to_string_lossy().starts_with(&format!("{}.orig", at.file_name().unwrap().to_string_lossy())))
                        .map(|e| std::fs::read_to_string(e.path()).unwrap())
                        .collect::<Vec<_>>();
                    prop_assert!(kept.contains(&format!("mine: {rel}\n")), "{}: {:?}", rel, kept);
                    prop_assert_eq!(kept.contains(&"older\n".to_owned()), *older, "{}: {:?}", rel, kept);
                }
            }
            let first = tree(&home);
            prop_assert_eq!(matches!(with_rust(&home, ""), Outcome::Failed(_)), elsewhere);
            prop_assert_eq!(tree(&home), first);
        }
    }
}
