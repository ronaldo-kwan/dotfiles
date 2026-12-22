//! dot ssh: an SSH key for this computer, and signed commits ("Verified" on GitHub).
//!
//! 1. Creates ~/.ssh/id_ed25519 if there's none (one key per computer, and the key never leaves
//!    it and never goes into a repo).
//! 2. Turns on commit signing with it (~/.config/git/signing.gitconfig, which ~/.gitconfig
//!    includes. Without a key there's no such file and nothing changes). dot install runs
//!    only this part ([`signing_config`]): it never creates keys.
//! 3. Adds the key to your GitHub account twice: to sign in (git over SSH, gh) and to show
//!    your commits as Verified. That needs one approval in the browser.
//!
//! Safe to run again: finished parts are skipped. (scripts/ssh-setup.sh did this before the
//! dot app.) It asks in a terminal (ssh-keygen's passphrase, gh's sign-in code), so the
//! window runs it in a terminal page.

use crate::check::{GH_KEY_SCOPES, gh_can_add_keys};
use crate::choices::Choices;
use crate::install::run_steps;
use crate::paths::Paths;
use crate::step::{Ctx, have, works};
use crate::ui::{Answer, Event, Outcome, Question, Ui};
use std::path::{Path, PathBuf};
use std::process::Command;

fn key(home: &Path) -> PathBuf {
    home.join(".ssh/id_ed25519")
}

fn public_key(home: &Path) -> PathBuf {
    home.join(".ssh/id_ed25519.pub")
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    crate::step::output(program, args).map(|o| o.trim_end().to_owned())
}

fn hostname() -> String {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|h| h.trim().to_owned())
        .filter(|h| !h.is_empty())
        .or_else(|| output("hostname", &[]))
        .unwrap_or_else(|| "this computer".into())
}

fn email() -> String {
    output("git", &["config", "user.email"]).unwrap_or_default()
}

// --- 1. Key -------------------------------------------------------------------------------

fn make_key(ctx: &Ctx) -> Outcome {
    let key = key(&ctx.paths.home);
    if key.is_file() {
        ctx.line(format!("already there: {}", ctx.tilde(&key)));
        if public_key(&ctx.paths.home).is_file() {
            return Outcome::Done;
        }
        return public_half(ctx, &key);
    }
    let yes = ctx.ui.ask(Question::YesNo {
        text: "Create an SSH key for this computer?".into(),
        yes: "Create Key",
        no: "Not Now",
        default: true,
    }) == Answer::Yes;
    if !yes {
        return Outcome::Skipped("you chose not to".into());
    }
    ctx.note("choose a passphrase (recommended). GNOME remembers it after you log in");
    let dir = key.parent().expect("~/.ssh");
    if let Err(e) = std::fs::create_dir_all(dir).and_then(|()| {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
    }) {
        return Outcome::Failed(format!("{}: {e}", ctx.tilde(dir)));
    }
    let mut c = Command::new("ssh-keygen");
    c.args([
        "-t",
        "ed25519",
        "-C",
        &format!("{} ({})", email(), hostname()),
        "-f",
    ])
    .arg(&key);
    if ctx.run(c) {
        Outcome::Done
    } else {
        Outcome::Failed("ssh-keygen didn't make the key".into())
    }
}

/// Makes id_ed25519.pub again from the key (only the key was copied from another computer, or
/// the .pub was deleted): signing and GitHub need it. Asks for the key's passphrase.
fn public_half(ctx: &Ctx, key: &Path) -> Outcome {
    ctx.note("its public half (.pub) is missing: making it again, which needs the passphrase");
    let made = Command::new("ssh-keygen")
        .arg("-y")
        .arg("-f")
        .arg(key)
        .stdin(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim_end().to_owned())
        .filter(|public| !public.is_empty());
    let Some(public) = made else {
        return Outcome::Failed("ssh-keygen couldn't make the public half".into());
    };
    let file = public_key(&ctx.paths.home);
    match std::fs::write(&file, format!("{public}\n")) {
        Ok(()) => Outcome::Done,
        Err(e) => Outcome::Failed(format!("{}: {e}", ctx.tilde(&file))),
    }
}

// --- 2. Signing -----------------------------------------------------------------------------

/// The settings that sign commits and tags with this key, and the list of keys git trusts
/// (yours, by your email).
pub fn signing_files(home: &Path, email: &str, public: &str) -> (String, String) {
    let signers = home.join(".config/git/allowed_signers");
    let fields: Vec<&str> = public.split_whitespace().take(2).collect();
    let allowed = format!("{email} {}\n", fields.join(" "));
    let config = format!(
        "# Written by ~/dotfiles (dot ssh / dot install): sign commits and tags with this\n\
         # computer's SSH key. To stop signing:\n\
         #   git config --file ~/.config/git/user.gitconfig commit.gpgsign false\n\
         # then dot install, which removes this file.\n\
         [gpg]\n\tformat = ssh\n\
         [gpg \"ssh\"]\n\tallowedSignersFile = {}\n\
         [user]\n\tsigningkey = {}\n\
         [commit]\n\tgpgsign = true\n\
         [tag]\n\tgpgsign = true\n",
        signers.display(),
        public_key(home).display()
    );
    (allowed, config)
}

/// Did you turn signing off: commit.gpgsign false in your own git settings? (Deleting
/// signing.gitconfig isn't enough: dot install writes it again.)
fn turned_off(home: &Path) -> bool {
    let mine = home.join(".config/git/user.gitconfig");
    output(
        "git",
        &[
            "config",
            "--file",
            &mine.to_string_lossy(),
            "--type=bool",
            "--get",
            "commit.gpgsign",
        ],
    )
    .as_deref()
        == Some("false")
}

/// Turns on signing with this computer's key (dot install runs only this). Skipped without
/// a key, without your email (GitHub matches a signature to you by it), or when you turned
/// it off.
pub fn signing_config(ctx: &Ctx) -> Outcome {
    let home = &ctx.paths.home;
    let Ok(public) = std::fs::read_to_string(public_key(home)) else {
        return Outcome::Skipped("no SSH key yet (run: dot ssh)".into());
    };
    if turned_off(home) {
        let file = home.join(".config/git/signing.gitconfig");
        if !ctx.dry_run
            && let Err(e) = std::fs::remove_file(&file)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Outcome::Failed(format!("{}: {e}", ctx.tilde(&file)));
        }
        return Outcome::Skipped(
            "you turned it off (commit.gpgsign in ~/.config/git/user.gitconfig)".into(),
        );
    }
    let email = email();
    if email.is_empty() {
        return Outcome::Skipped(
            "git doesn't know your email yet (dot install asks for it)".into(),
        );
    }
    if ctx.dry_run {
        ctx.line("would sign commits and tags with this computer's SSH key");
        return Outcome::Done;
    }
    let (allowed, config) = signing_files(home, &email, &public);
    let git = home.join(".config/git");
    let written = std::fs::create_dir_all(&git)
        .and_then(|()| std::fs::write(git.join("allowed_signers"), allowed))
        .and_then(|()| std::fs::write(git.join("signing.gitconfig"), config));
    match written {
        Ok(()) => {
            ctx.line(format!(
                "commits and tags are now signed with {}",
                ctx.tilde(&public_key(home))
            ));
            Outcome::Done
        }
        Err(e) => Outcome::Failed(format!("{}: {e}", ctx.tilde(&git))),
    }
}

// --- 3. GitHub ------------------------------------------------------------------------------

/// Is this key on GitHub already, as this type (keys: signing in, or ssh_signing_keys)?
fn on_github(public: &str, kind: &str) -> bool {
    let key = public.split_whitespace().nth(1).unwrap_or_default();
    !key.is_empty()
        && output(
            "gh",
            &[
                "api",
                &format!("user/{kind}"),
                "--paginate",
                "--jq",
                ".[].key",
            ],
        )
        .is_some_and(|keys| keys.contains(key))
}

fn add_to_github(ctx: &Ctx) -> Outcome {
    let home = &ctx.paths.home;
    let Ok(public) = std::fs::read_to_string(public_key(home)) else {
        return Outcome::Skipped("no SSH key yet".into());
    };
    if !have("gh") || !works("gh", &["auth", "status"]) {
        return Outcome::Skipped(
            "gh isn't signed in (run: gh auth login, then dot ssh again)".into(),
        );
    }
    // Adding keys needs two extra permissions for gh. Ask GitHub for them once.
    if !works("gh", &["api", "user/keys"]) || !works("gh", &["api", "user/ssh_signing_keys"]) {
        ctx.note("gh needs permission to add keys: approve it in the browser that opens");
        let mut c = Command::new("gh");
        c.args(["auth", "refresh", "-h", "github.com", "-s", GH_KEY_SCOPES]);
        if !ctx.run(c) {
            return Outcome::Failed("gh didn't get the permission to add keys".into());
        }
    }
    let month = output("date", &["+%Y-%m"]).unwrap_or_default();
    let title = format!("{} ({month})", hostname());
    let mut failed = false;
    for (kind, kind_arg, what) in [
        ("keys", "authentication", "signing in"),
        ("ssh_signing_keys", "signing", "Verified commits"),
    ] {
        if on_github(&public, kind) {
            ctx.line(format!("already on GitHub for {what}"));
            continue;
        }
        let mut c = Command::new("gh");
        c.args(["ssh-key", "add"])
            .arg(public_key(home))
            .args(["--type", kind_arg, "--title", &title]);
        failed |= !ctx.run(c);
    }
    // Done: take that permission away again, so a leaked gh sign-in can't be used to add
    // someone else's key to your account.
    if gh_can_add_keys() == Some(true) {
        ctx.note("removing gh's permission to add keys again: approve once more in the browser");
        let mut c = Command::new("gh");
        c.args([
            "auth",
            "refresh",
            "-h",
            "github.com",
            "--remove-scopes",
            GH_KEY_SCOPES,
        ]);
        failed |= !ctx.run(c);
    }
    if failed {
        Outcome::Failed("gh couldn't add the key, or take its permission away again".into())
    } else {
        Outcome::Done
    }
}

/// Runs dot ssh. The exit code: 0 worked (or there was nothing to do), 1 a step failed.
pub fn run(paths: &Paths, ui: &dyn Ui) -> u8 {
    ui.event(Event::Header {
        title: "SSH key and signed commits".into(),
        lines: vec![
            "Creates an SSH key for this computer if there's none, signs your commits".into(),
            "with it, and adds it to GitHub (one approval in the browser).".into(),
        ],
    });
    let choices = Choices::load(&paths.choices_file());
    let ctx = Ctx {
        paths,
        choices: &choices,
        ui,
        dry_run: false,
    };
    let code = run_steps(
        &ctx,
        &[
            ("SSH key for this computer", make_key),
            ("Sign commits with it", signing_config),
            ("Add it to GitHub", add_to_github),
        ],
    );
    if code == 0 {
        ui.event(Event::Text(
            "\nCheck: your next commit shows \"Verified\" on GitHub. Locally: git log --show-signature -1"
                .into(),
        ));
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signing_with_this_computers_key() {
        let home = Path::new("/home/me");
        let (allowed, config) = signing_files(
            home,
            "me@example.org",
            "ssh-ed25519 AAAAC3Nza me@example.org (laptop)\n",
        );
        assert_eq!(allowed, "me@example.org ssh-ed25519 AAAAC3Nza\n");
        assert!(config.contains("[gpg]\n\tformat = ssh\n"));
        assert!(config.contains("allowedSignersFile = /home/me/.config/git/allowed_signers\n"));
        assert!(config.contains("signingkey = /home/me/.ssh/id_ed25519.pub\n"));
        assert!(config.contains("[commit]\n\tgpgsign = true\n[tag]\n\tgpgsign = true\n"));
    }

    fn in_home(home: &Path, check: impl FnOnce(&Ctx)) {
        let paths = Paths {
            home: home.into(),
            dotfiles: home.join("d"),
            vault: home.join("v"),
        };
        let ui = crate::ui::Recorder::default();
        check(&Ctx {
            paths: &paths,
            choices: &Choices::default(),
            ui: &ui,
            dry_run: false,
        });
    }

    #[test]
    fn a_key_without_its_public_half_gets_it_back() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir(t.path().join(".ssh")).unwrap();
        let made = Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-C", "", "-f"])
            .arg(key(t.path()))
            .status();
        if !made.is_ok_and(|s| s.success()) {
            return; // no ssh-keygen here
        }
        let public = std::fs::read_to_string(public_key(t.path())).unwrap();
        std::fs::remove_file(public_key(t.path())).unwrap();
        in_home(t.path(), |ctx| assert_eq!(make_key(ctx), Outcome::Done));
        let again = std::fs::read_to_string(public_key(t.path())).unwrap();
        assert_eq!(again.trim(), public.trim());
    }

    #[test]
    fn signing_turned_off_stays_off() {
        let t = tempfile::tempdir().unwrap();
        let git = t.path().join(".config/git");
        std::fs::create_dir_all(&git).unwrap();
        std::fs::create_dir(t.path().join(".ssh")).unwrap();
        std::fs::write(public_key(t.path()), "ssh-ed25519 AAAA me\n").unwrap();
        std::fs::write(
            git.join("signing.gitconfig"),
            "[commit]\n\tgpgsign = true\n",
        )
        .unwrap();
        std::fs::write(git.join("user.gitconfig"), "[commit]\n\tgpgsign = no\n").unwrap();
        in_home(t.path(), |ctx| {
            assert!(matches!(signing_config(ctx), Outcome::Skipped(why) if why.contains("off")));
        });
        assert!(!git.join("signing.gitconfig").exists());
    }

    #[test]
    fn no_key_no_signing() {
        let t = tempfile::tempdir().unwrap();
        let paths = Paths {
            home: t.path().into(),
            dotfiles: t.path().join("d"),
            vault: t.path().join("v"),
        };
        let ui = crate::ui::Recorder::default();
        let ctx = Ctx {
            paths: &paths,
            choices: &Choices::default(),
            ui: &ui,
            dry_run: false,
        };
        assert!(matches!(signing_config(&ctx), Outcome::Skipped(_)));
        assert!(!t.path().join(".config/git/signing.gitconfig").exists());
    }
}
