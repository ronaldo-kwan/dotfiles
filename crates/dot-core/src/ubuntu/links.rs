//! Links the config files in home/ into your home folder: each file in home/<app>/ gets a
//! link at the same place under ~ (home/bat/.config/bat/config → ~/.config/bat/config).
//! What GNU stow did for install.sh before (`stow --no-folding --restow`), so the links are the same:
//! relative, one per file (never a link to a whole folder, so apps that write extra files
//! into their config folder, like btop's log, don't write them into the repo).
//!
//! Before linking, a real file in the way is kept as <name>.orig (or <name>.orig.<date>
//! when there's already one: that's yours from before the dotfiles), and a broken link
//! is removed (left over when the repo's folders moved, before v2.0.0).

use crate::step::{self, Ctx};
use crate::ui::Outcome;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

/// One config file: where it is in the repo, and where its link goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigFile {
    pub source: PathBuf,
    /// Its place in the home folder, relative to it: ".config/bat/config".
    pub rel: PathBuf,
}

/// Every file in these folders of home/ (not links, as stow), each folder's in name order.
pub fn config_files(config_dir: &Path, packages: &[&str]) -> Vec<ConfigFile> {
    let mut out = Vec::new();
    for p in packages {
        let root = config_dir.join(p);
        let mut files = Vec::new();
        walk(&root, &mut files);
        files.sort();
        out.extend(files.into_iter().map(|source| {
            ConfigFile {
                rel: source
                    .strip_prefix(&root)
                    .expect("under root")
                    .to_path_buf(),
                source,
            }
        }));
    }
    out
}

fn walk(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() {
            walk(&e.path(), files);
        } else if kind.is_file() {
            files.push(e.path());
        }
    }
}

/// `to` as seen from the folder `from`, without resolving links: both absolute.
pub fn relative(from: &Path, to: &Path) -> PathBuf {
    let (from, to) = (normal(from), normal(to));
    let from: Vec<Component> = from.components().collect();
    let to_c: Vec<Component> = to.components().collect();
    let same = from.iter().zip(&to_c).take_while(|(a, b)| a == b).count();
    let mut rel = PathBuf::new();
    for _ in same..from.len() {
        rel.push("..");
    }
    for c in &to_c[same..] {
        rel.push(c.as_os_str());
    }
    rel
}

/// A path with its "." and ".." taken out, as written (links aren't followed).
fn normal(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c.as_os_str()),
        }
    }
    out
}

/// The step: moves aside what's in the way, links every chosen config file, and builds
/// bat's theme cache.
pub fn link_configs(ctx: &Ctx) -> Outcome {
    let packages = ctx.choices.packages();
    let files = config_files(&ctx.paths.config_dir(), &packages);
    let home = &ctx.paths.home;
    let mut failed = false;
    for f in &files {
        let target = home.join(&f.rel);
        let Ok(meta) = std::fs::symlink_metadata(&target) else {
            continue;
        };
        if through_a_folder(&target, &f.source) {
            continue;
        }
        if meta.file_type().is_symlink() {
            if !target.exists() {
                let mut c = Command::new("rm");
                c.arg(&target);
                failed |= !ctx.run(c);
                ctx.did(format!("removed the broken link {}", ctx.tilde(&target)));
            }
            continue;
        }
        let mut backup = PathBuf::from(format!("{}.orig", target.display()));
        if std::fs::symlink_metadata(&backup).is_ok() {
            backup = PathBuf::from(format!("{}.orig.{}", target.display(), now()));
        }
        let mut c = Command::new("mv");
        c.arg(&target).arg(&backup);
        failed |= !ctx.run(c);
        ctx.did(format!(
            "kept existing {} as {}",
            ctx.tilde(&target),
            ctx.tilde(&backup)
        ));
    }

    if ctx.dry_run {
        ctx.line(format!(
            "would link {} config files: {}",
            files.len(),
            packages.join(" ")
        ));
    } else {
        let mut elsewhere = Vec::new();
        let mut made = 0;
        for f in &files {
            match link(&home.join(&f.rel), &f.source) {
                Ok(true) => made += 1,
                Ok(false) => {}
                Err(LinkError::Elsewhere) => elsewhere.push(ctx.tilde(&home.join(&f.rel))),
                Err(LinkError::Io(e)) => {
                    ctx.warn(format!("{}: {e}", ctx.tilde(&home.join(&f.rel))));
                    failed = true;
                }
            }
        }
        if !elsewhere.is_empty() {
            ctx.warn(format!(
                "left as they are, since they link somewhere else: {} (remove them, then dot install)",
                elsewhere.join(", ")
            ));
            failed = true;
        }
        ctx.line(format!("linked: {}", packages.join(" ")));
        if made > 0 {
            ctx.did(if made == 1 {
                "1 new settings file linked".to_owned()
            } else {
                format!("{made} new settings files linked")
            });
        }
    }

    // bat reads its themes from a cache: add the Catppuccin one from ~/.config/bat/themes.
    if packages.contains(&"bat") && step::have("batcat") && !bat_theme_ok() {
        let mut c = Command::new("batcat");
        c.args(["cache", "--build"]);
        if ctx.run_quiet(c) {
            ctx.did("bat: Catppuccin Mocha theme ready");
        }
    }
    if failed {
        Outcome::Failed("some files weren't linked".into())
    } else {
        Outcome::Done
    }
}

/// Is `target` the repo's own file, because a folder above it is the link (~/.config/bat →
/// home/bat/.config/bat)? It's in place then: moving it aside would move the repo's file.
fn through_a_folder(target: &Path, source: &Path) -> bool {
    std::fs::symlink_metadata(target).is_ok_and(|m| !m.is_symlink())
        && std::fs::canonicalize(target)
            .is_ok_and(|t| std::fs::canonicalize(source).is_ok_and(|s| s == t))
}

enum LinkError {
    /// A link that points somewhere else is in the way (not one of the dotfiles').
    Elsewhere,
    Io(std::io::Error),
}

/// Makes `target` a relative link to `source`: nothing to do if it is one already. A link
/// to the same file written another way is replaced. Relative from where the folders really
/// are: a link is followed from the folder it's in, so with ~/.config a link to somewhere
/// else, "../.." from ~/.config/bat would climb from there instead.
/// Links `target` to `source`. True when it made the link, false when it was there already.
fn link(target: &Path, source: &Path) -> Result<bool, LinkError> {
    if through_a_folder(target, source) {
        return Ok(false);
    }
    let dir = target.parent().expect("in the home folder");
    std::fs::create_dir_all(dir).map_err(LinkError::Io)?;
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let want = relative(&real(dir), &real(source));
    match std::fs::read_link(target) {
        Ok(now) if now == want => return Ok(false),
        Ok(_) => {
            let same = std::fs::canonicalize(target).ok() == std::fs::canonicalize(source).ok();
            if !same {
                return Err(LinkError::Elsewhere);
            }
            std::fs::remove_file(target).map_err(LinkError::Io)?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(LinkError::Io(e)),
    }
    std::os::unix::fs::symlink(&want, target).map_err(LinkError::Io)?;
    Ok(true)
}

/// Does bat know its Catppuccin theme? (It reads themes from a cache that `batcat cache
/// --build` makes from ~/.config/bat/themes.)
pub fn bat_theme_ok() -> bool {
    Command::new("batcat")
        .arg("--list-themes")
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("Catppuccin Mocha"))
}

/// Now, as 20261203-211500 (for a second backup's name).
fn now() -> String {
    Command::new("date")
        .arg("+%Y%m%d-%H%M%S")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_else(|_| "new".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    mod relative_paths {
        use super::*;
        use proptest::prelude::*;

        fn path() -> impl Strategy<Value = PathBuf> {
            proptest::collection::vec(
                prop_oneof![Just("a"), Just("b"), Just(".."), Just("."), Just("é")],
                0..6,
            )
            .prop_map(|parts| Path::new("/").join(parts.join("/")))
        }

        proptest! {
            #![proptest_config(crate::cases(512))]
            /// Invariant: followed from `from` (without links on the way), the relative path
            /// gets to `to`. It goes up only as far as it must, and only at its start.
            #[test]
            fn relative_gets_there(from in path(), to in path()) {
                let rel = relative(&from, &to);
                prop_assert!(rel.is_relative());
                prop_assert_eq!(normal(&normal(&from).join(&rel)), normal(&to));
                let parts: Vec<Component> = rel.components().collect();
                let ups = parts.iter().take_while(|c| **c == Component::ParentDir).count();
                prop_assert!(parts[ups..].iter().all(|c| matches!(c, Component::Normal(_))), "{}", rel.display());
                let (f, t) = (normal(&from), normal(&to));
                let shared = f.components().zip(t.components()).take_while(|(a, b)| a == b).count();
                prop_assert_eq!(ups, f.components().count() - shared);
            }
        }
    }

    /// A whole config folder linked into the repo: its files are in place already. (Once, the
    /// repo's own file was moved to config.orig, and the link made in its place led nowhere.)
    #[test]
    fn a_file_in_a_linked_folder_is_left_alone() {
        let t = tempfile::tempdir().unwrap();
        let paths = crate::paths::Paths {
            home: t.path().join("me"),
            dotfiles: t.path().join("d"),
            vault: t.path().join("v"),
        };
        let folder = paths.config_dir().join("btop/.config/btop");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(paths.home.join(".config")).unwrap();
        std::fs::write(folder.join("btop.conf"), "mine").unwrap();
        std::os::unix::fs::symlink(&folder, paths.home.join(".config/btop")).unwrap();
        let ui = crate::ui::Recorder::default();
        let choices = crate::choices::Choices::from("terminal", "", None);
        assert!(choices.packages().contains(&"btop"));
        let done = link_configs(&Ctx {
            paths: &paths,
            choices: &choices,
            ui: &ui,
            dry_run: false,
        });
        assert_eq!(done, Outcome::Done);
        let names: Vec<_> = std::fs::read_dir(&folder).unwrap().flatten().collect();
        assert_eq!(names.len(), 1, "{names:?}");
        assert_eq!(
            std::fs::read_to_string(folder.join("btop.conf")).unwrap(),
            "mine"
        );
    }

    #[test]
    fn relative_paths() {
        assert_eq!(
            relative(
                Path::new("/h/.config/bat"),
                Path::new("/h/code/d/home/bat/.config/bat/config")
            ),
            PathBuf::from("../../code/d/home/bat/.config/bat/config")
        );
        assert_eq!(
            relative(Path::new("/h"), Path::new("/h/code/d/home/bash/.bashrc")),
            PathBuf::from("code/d/home/bash/.bashrc")
        );
        assert_eq!(
            relative(Path::new("/h/./a/../b"), Path::new("/x/y")),
            PathBuf::from("../../x/y")
        );
    }
}
