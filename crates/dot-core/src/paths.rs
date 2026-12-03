//! Where things are: the dotfiles folder and the notes.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub home: PathBuf,
    /// The dotfiles repo: normally ~/code/github/dotfiles.
    pub dotfiles: PathBuf,
    /// Your notes: the Obsidian vault, a private GitHub repo of its own.
    pub vault: PathBuf,
}

impl Paths {
    /// Finds them the way .bashrc does: $DOTFILES if it's set; else the folder ~/.bashrc
    /// links into (it may not be the usual one, see DOTFILES_DIR in bootstrap.sh); else
    /// ~/code/github/dotfiles. An error if that has no dot in it.
    pub fn discover() -> Result<Paths, String> {
        let home = std::env::var_os("HOME")
            .filter(|h| !h.is_empty())
            .map(PathBuf::from)
            .ok_or("HOME isn't set")?;
        let from_env = std::env::var_os("DOTFILES")
            .filter(|d| !d.is_empty())
            .map(PathBuf::from);
        Paths::find(&home, from_env)
    }

    /// [`Paths::discover`], with HOME and $DOTFILES given (for tests).
    pub fn find(home: &Path, from_env: Option<PathBuf>) -> Result<Paths, String> {
        let default = home.join("code/github/dotfiles");
        let dotfiles = from_env
            .or_else(|| {
                let bashrc = std::fs::canonicalize(home.join(".bashrc")).ok()?;
                let dir = bashrc.parent()?.parent()?.parent()?;
                (bashrc.ends_with("home/bash/.bashrc") && dir.join("dot").is_file())
                    .then(|| dir.to_path_buf())
            })
            .unwrap_or(default);
        if !dotfiles.join("dot").is_file() {
            return Err(format!(
                "the dotfiles aren't in {} (set DOTFILES to where they are)",
                dotfiles.display()
            ));
        }
        Ok(Paths {
            home: home.to_path_buf(),
            vault: home.join("Documents/Obsidian Vault"),
            dotfiles,
        })
    }

    /// A folder as dot shows it: "notes" for the vault, ~ for the home folder.
    pub fn name(&self, dir: &Path) -> String {
        if dir == self.vault {
            return "notes".into();
        }
        self.tilde(dir)
    }

    /// setup/: the snapshots and lists.
    pub fn setup(&self) -> PathBuf {
        self.dotfiles.join("setup")
    }

    /// home/: the config files, one folder per app, linked into the home folder.
    pub fn config_dir(&self) -> PathBuf {
        self.dotfiles.join("home")
    }

    /// What was chosen on the website (bootstrap.sh writes it).
    pub fn choices_file(&self) -> PathBuf {
        self.home.join(".config/dotfiles/choices")
    }

    /// A folder's path, with ~ for the home folder: for commands to type.
    pub fn tilde(&self, dir: &Path) -> String {
        match dir.strip_prefix(&self.home) {
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => dir.display().to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn dotfiles_in(dir: &Path) {
        std::fs::create_dir_all(dir.join("home/bash")).unwrap();
        std::fs::write(dir.join("dot"), "").unwrap();
        std::fs::write(dir.join("home/bash/.bashrc"), "").unwrap();
    }

    #[test]
    fn from_where_bashrc_links_to() {
        let t = tempfile::tempdir().unwrap();
        let elsewhere = t.path().join("src/dots");
        dotfiles_in(&elsewhere);
        symlink(
            elsewhere.join("home/bash/.bashrc"),
            t.path().join(".bashrc"),
        )
        .unwrap();
        let p = Paths::find(t.path(), None).unwrap();
        assert_eq!(p.dotfiles, std::fs::canonicalize(&elsewhere).unwrap());
    }

    #[test]
    fn the_usual_folder_without_a_link() {
        let t = tempfile::tempdir().unwrap();
        dotfiles_in(&t.path().join("code/github/dotfiles"));
        let p = Paths::find(t.path(), None).unwrap();
        assert_eq!(p.dotfiles, t.path().join("code/github/dotfiles"));
        assert_eq!(p.name(&p.dotfiles), "~/code/github/dotfiles");
        assert_eq!(p.name(&p.vault), "notes");
    }

    #[test]
    fn dotfiles_env_wins_and_must_have_dot() {
        let t = tempfile::tempdir().unwrap();
        dotfiles_in(&t.path().join("code/github/dotfiles"));
        let other = t.path().join("other");
        assert!(Paths::find(t.path(), Some(other.clone())).is_err());
        dotfiles_in(&other);
        assert_eq!(
            Paths::find(t.path(), Some(other.clone())).unwrap().dotfiles,
            other
        );
    }
}
