//! Storyteller: e-books read along with their audiobooks, run in Docker from
//! setup/apps/storyteller/compose.yaml. Its secret key is made on each computer and never
//! saved in the repo. Everything of its own is in ~/apps/storyteller: the key, and its library
//! in data. It used to be in two places ([`old_places`]), which an install moves there.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Its compose file, under setup/.
pub const COMPOSE: &str = "apps/storyteller/compose.yaml";
/// Its container's name (compose.yaml's container_name).
pub const CONTAINER: &str = "storyteller";
/// Where it opens.
pub const ADDRESS: &str = "http://localhost:8001";

/// Its secret key (compose.yaml's secrets: file).
pub fn key_file(home: &Path) -> PathBuf {
    home.join("apps/storyteller/STORYTELLER_SECRET_KEY.txt")
}

/// Its library (compose.yaml's /data volume).
pub fn library(home: &Path) -> PathBuf {
    home.join("apps/storyteller/data")
}

/// What's still where it used to be, and where it goes now: the key was in ~/storyteller and
/// the library in ~/Documents/Storyteller. Only what isn't in its new place yet, so nothing
/// there is ever replaced. A folder without Storyteller's database isn't its library.
pub fn old_places(home: &Path) -> Vec<(PathBuf, PathBuf)> {
    let has_key = |p: &Path| std::fs::read(p).is_ok_and(|t| !t.trim_ascii().is_empty());
    let mut moves = Vec::new();
    let (old, new) = (
        home.join("storyteller/STORYTELLER_SECRET_KEY.txt"),
        key_file(home),
    );
    if has_key(&old) && !has_key(&new) {
        moves.push((old, new));
    }
    let (old, new) = (home.join("Documents/Storyteller"), library(home));
    let empty = std::fs::read_dir(&new).map_or(!new.exists(), |mut d| d.next().is_none());
    if old.join("storyteller.db").is_file() && empty {
        moves.push((old, new));
    }
    moves
}

/// Moves what's in [`old_places`], so installing it again finds the same library and key.
/// Only while its container is gone: Docker has to answer to know that. An error stops the
/// install, since starting without them would make an empty library and a new key.
pub fn move_old(home: &Path) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let moves = old_places(home);
    if moves.is_empty() {
        return Ok(moves);
    }
    if output(&["ps", "-q"]).is_none() {
        return Err("Docker isn't answering, so its library can't be moved safely".into());
    }
    if is_here() {
        return Err("its container is still here, so its library can't be moved".into());
    }
    move_all(&moves)?;
    Ok(moves)
}

/// Moves each one, making the folder it goes in.
fn move_all(moves: &[(PathBuf, PathBuf)]) -> Result<(), String> {
    for (old, new) in moves {
        new.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::rename(old, new))
            .map_err(|e| {
                format!(
                    "couldn't move {} to {} ({e}): move it yourself, then try again",
                    old.display(),
                    new.display()
                )
            })?;
    }
    Ok(())
}

/// Where the background start writes what Docker said.
pub fn log_file(home: &Path) -> PathBuf {
    home.join(".cache/dotfiles/storyteller.log")
}

/// A new secret key: 32 random bytes, as hex, on one line.
pub fn new_key() -> Result<String, String> {
    use std::io::Read;
    let mut bytes = [0u8; 32];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .map_err(|e| format!("couldn't read random bytes: {e}"))?;
    Ok(key_text(&bytes))
}

/// [`new_key`]'s text for these bytes.
pub fn key_text(bytes: &[u8]) -> String {
    let mut s: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    s.push('\n');
    s
}

/// Makes the secret key, readable only by you, unless there is one: an existing key is
/// never replaced (Storyteller needs the same key to read what it saved). An empty file isn't
/// a key: Docker would start Storyteller with it all the same. Also makes the library folder,
/// so Docker doesn't make it as root. Says whether it made the key.
pub fn make_key(home: &Path) -> Result<bool, String> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let lib = library(home);
    std::fs::create_dir_all(&lib).map_err(|e| format!("couldn't make {}: {e}", lib.display()))?;
    let key = key_file(home);
    match std::fs::read(&key) {
        Ok(text) if !text.trim_ascii().is_empty() => return Ok(false),
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            return Err(format!("couldn't read {}: {e}", key.display()));
        }
        _ => {}
    }
    let dir = key.parent().unwrap_or(home);
    std::fs::create_dir_all(dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
    let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    // Written whole under another name first, so stopping halfway never leaves part of a key.
    let text = new_key()?;
    let part = key.with_extension("new");
    let _ = std::fs::remove_file(&part);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&part)
        .and_then(|mut f| f.write_all(text.as_bytes()).and_then(|()| f.sync_all()))
        .and_then(|()| std::fs::rename(&part, &key))
        .map_err(|e| format!("couldn't make {}: {e}", key.display()))?;
    Ok(true)
}

/// `s` in single quotes, for a shell.
pub fn quoted(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The docker group's ID, in /etc/group's text.
pub fn docker_gid(group_file: &str) -> Option<u32> {
    group_file.lines().find_map(|l| {
        let f: Vec<&str> = l.split(':').collect();
        (f.len() >= 3 && f[0] == "docker")
            .then(|| f[2].parse().ok())
            .flatten()
    })
}

/// Whether a process with this /proc/self/status can use Docker now: it's root, or it has
/// the docker group (which you get at your next login after being added to it).
pub fn has_docker_now(status: &str, gid: Option<u32>) -> bool {
    let field = |name: &str| -> Vec<u32> {
        status
            .lines()
            .find_map(|l| l.strip_prefix(name))
            .map(|v| {
                v.split_whitespace()
                    .filter_map(|n| n.parse().ok())
                    .collect()
            })
            .unwrap_or_default()
    };
    field("Uid:").get(1) == Some(&0) || gid.is_some_and(|g| field("Groups:").contains(&g))
}

/// A docker command. Right after you're added to the docker group, this login doesn't have
/// it yet: then it runs through `sg docker`, which needs no password for a member.
pub fn docker(args: &[&str]) -> Command {
    let groups = std::fs::read_to_string("/etc/group").unwrap_or_default();
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let user = std::env::var("USER").unwrap_or_default();
    docker_for(args, &status, &groups, &user)
}

/// [`docker`], for this process's status, /etc/group and user name.
pub fn docker_for(args: &[&str], status: &str, group_file: &str, user: &str) -> Command {
    let member = crate::apps::in_group(group_file, "docker", user);
    if has_docker_now(status, docker_gid(group_file)) || !member {
        let mut c = Command::new("docker");
        c.args(args);
        return c;
    }
    let line: Vec<String> = std::iter::once("docker")
        .chain(args.iter().copied())
        .map(quoted)
        .collect();
    let mut c = Command::new("sg");
    c.args(["docker", "-c", &line.join(" ")]);
    c
}

/// A docker command's output, or None if it failed (or Docker isn't there).
fn output(args: &[&str]) -> Option<String> {
    let out = docker(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Docker's containers' names, running or not (none when Docker isn't there).
pub fn container_names() -> std::collections::BTreeSet<String> {
    output(&["ps", "-a", "--format", "{{.Names}}"])
        .unwrap_or_default()
        .lines()
        .map(|l| l.trim().to_owned())
        .filter(|l| !l.is_empty())
        .collect()
}

/// Whether its container is here (running or not).
pub fn is_here() -> bool {
    output(&["container", "inspect", "--format", "{{.Name}}", CONTAINER]).is_some()
}

/// Starts it in the background: Docker downloads its image (several GB) and starts it,
/// writing what it says to [`log_file`]. It goes on after dot apps ends.
pub fn start(setup: &Path, home: &Path) -> Result<(), String> {
    let compose = setup.join(COMPOSE);
    let log = log_file(home);
    if let Some(dir) = log.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let out =
        std::fs::File::create(&log).map_err(|e| format!("couldn't make {}: {e}", log.display()))?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    let file = compose.to_string_lossy();
    let mut c = docker(&["compose", "-f", &file, "up", "-d"]);
    // Its own process group: stopping dot apps (Ctrl+C, closing the window) doesn't stop it.
    use std::os::unix::process::CommandExt;
    c.env("HOME", home)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .process_group(0);
    c.spawn()
        .map(|_| ())
        .map_err(|e| format!("couldn't start docker compose: {e}"))
}

/// Removes its container and its image. Its library and secret key stay.
pub fn remove() -> Result<(), String> {
    let image = output(&[
        "container",
        "inspect",
        "--format",
        "{{.Config.Image}}",
        CONTAINER,
    ])
    .map(|s| s.trim().to_owned())
    .unwrap_or_default();
    let ok = |args: &[&str]| {
        docker(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    if !ok(&["rm", "-f", CONTAINER]) {
        return Err("Docker couldn't remove Storyteller's container".into());
    }
    if !image.is_empty() && !ok(&["image", "rm", &image]) {
        return Err(format!(
            "Docker couldn't remove Storyteller's image ({image})"
        ));
    }
    Ok(())
}

/// What it needs that this computer neither has nor is going to get, in words, or None when
/// nothing's missing. (Without this, leaving out Docker Compose or the NVIDIA driver on the
/// website made its step fail every time.)
pub fn lacks(docker: bool, compose: bool, toolkit: bool) -> Option<&'static str> {
    if !docker {
        Some("Docker isn't installed")
    } else if !compose {
        Some("Docker Compose isn't installed")
    } else if !toolkit {
        Some("Docker isn't set up to use the NVIDIA card")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_key_file_is_replaced() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let key = key_file(t.path());
        std::fs::create_dir_all(key.parent().unwrap()).unwrap();
        for empty in ["", "\n"] {
            std::fs::write(&key, empty).unwrap();
            assert_eq!(make_key(t.path()), Ok(true));
            assert_eq!(std::fs::read_to_string(&key).unwrap().trim().len(), 64);
            let mode = std::fs::metadata(&key).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // Nothing left over beside the key and the library, and yours is never touched.
        let mut there: Vec<_> = std::fs::read_dir(key.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        there.sort();
        assert_eq!(there, ["STORYTELLER_SECRET_KEY.txt", "data"]);
        std::fs::write(&key, "mine").unwrap();
        assert_eq!(make_key(t.path()), Ok(false));
        assert_eq!(std::fs::read_to_string(&key).unwrap(), "mine");
    }

    #[test]
    fn an_old_library_and_key_move_to_the_new_place() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path();
        assert!(old_places(home).is_empty(), "a new computer");
        let old_key = home.join("storyteller/STORYTELLER_SECRET_KEY.txt");
        let old_lib = home.join("Documents/Storyteller");
        std::fs::create_dir_all(old_key.parent().unwrap()).unwrap();
        std::fs::create_dir_all(old_lib.join("library")).unwrap();
        std::fs::write(&old_key, "\n").unwrap();
        assert!(
            old_places(home).is_empty(),
            "an empty key, and a folder without its database"
        );
        std::fs::write(&old_key, "mine").unwrap();
        std::fs::write(old_lib.join("storyteller.db"), "books").unwrap();
        // An empty folder in the new place doesn't stop the library going there.
        std::fs::create_dir_all(library(home)).unwrap();
        let moves = old_places(home);
        assert_eq!(moves.len(), 2);
        move_all(&moves).unwrap();
        assert!(!old_key.exists() && !old_lib.exists());
        assert_eq!(make_key(home), Ok(false), "the same key is kept");
        assert_eq!(std::fs::read_to_string(key_file(home)).unwrap(), "mine");
        assert!(library(home).join("library").is_dir());
        assert!(old_places(home).is_empty(), "only once");
    }

    #[test]
    fn what_is_in_the_new_place_is_never_replaced() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path();
        for (dir, text) in [
            (home.join("Documents/Storyteller"), "old"),
            (library(home), "new"),
        ] {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("storyteller.db"), text).unwrap();
        }
        std::fs::create_dir_all(home.join("storyteller")).unwrap();
        std::fs::write(home.join("storyteller/STORYTELLER_SECRET_KEY.txt"), "old").unwrap();
        std::fs::write(key_file(home), "new").unwrap();
        assert!(old_places(home).is_empty());
    }

    #[test]
    fn what_it_lacks_is_said() {
        assert_eq!(lacks(true, true, true), None);
        assert_eq!(lacks(false, false, false), Some("Docker isn't installed"));
        assert_eq!(
            lacks(true, false, true),
            Some("Docker Compose isn't installed")
        );
        assert!(lacks(true, true, false).unwrap().contains("NVIDIA"));
    }

    const GROUPS: &str = "root:x:0:\nsudo:x:27:me\ndocker:x:984:me,other\n";

    #[test]
    fn the_saved_compose_file_works_for_any_user() {
        let root =
            PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../../setup");
        let text = std::fs::read_to_string(root.join(COMPOSE)).unwrap();
        assert!(!text.contains("/home/"), "a home folder is written into it");
        assert!(text.contains("${HOME}/apps/storyteller/data:/data"));
        assert!(text.contains("file: ${HOME}/apps/storyteller/STORYTELLER_SECRET_KEY.txt"));
        assert!(text.contains(&format!("container_name: {CONTAINER}")));
        assert!(text.contains("\"8001:8001\""), "it opens at {ADDRESS}");
        assert!(
            text.contains("name: storyteller"),
            "the project keeps its name"
        );
    }

    #[test]
    fn a_key_is_64_hex_digits_on_a_line() {
        assert_eq!(key_text(&[0, 15, 255]), "000fff\n");
        let k = new_key().unwrap();
        assert_eq!(k.len(), 65);
        assert!(k.trim_end().chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(k, new_key().unwrap());
    }

    #[test]
    fn the_key_is_made_once_and_only_you_can_read_it() {
        use std::os::unix::fs::PermissionsExt;
        let home = std::env::temp_dir().join(format!("storyteller-key-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        assert!(make_key(&home).unwrap());
        let first = std::fs::read_to_string(key_file(&home)).unwrap();
        let mode = std::fs::metadata(key_file(&home))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(
            library(&home).is_dir(),
            "the library folder is yours, not Docker's"
        );
        assert!(!make_key(&home).unwrap(), "an existing key is kept");
        assert_eq!(std::fs::read_to_string(key_file(&home)).unwrap(), first);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn docker_runs_through_sg_until_your_next_login() {
        let args = ["compose", "-f", "/x/it's here.yaml", "up", "-d"];
        let shown = |c: &Command| {
            std::iter::once(c.get_program())
                .chain(c.get_args())
                .map(|a| a.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        // Has the group already: docker itself.
        let now = "Uid:\t1000\t1000\t1000\t1000\nGroups:\t27 984 1000\n";
        assert_eq!(shown(&docker_for(&args, now, GROUPS, "me"))[0], "docker");
        // Added, but not since logging in: sg, with every word quoted.
        let before = "Uid:\t1000\t1000\t1000\t1000\nGroups:\t27 1000\n";
        assert_eq!(
            shown(&docker_for(&args, before, GROUPS, "me")),
            [
                "sg",
                "docker",
                "-c",
                r"'docker' 'compose' '-f' '/x/it'\''s here.yaml' 'up' '-d'"
            ]
        );
        // Root, or not a member at all: docker itself (sg would ask for a password).
        let root = "Uid:\t0\t0\t0\t0\nGroups:\t0\n";
        assert_eq!(shown(&docker_for(&args, root, GROUPS, "me"))[0], "docker");
        assert_eq!(
            shown(&docker_for(&args, before, GROUPS, "nobody"))[0],
            "docker"
        );
        assert_eq!(docker_gid(GROUPS), Some(984));
        assert_eq!(docker_gid("root:x:0:\n"), None);
    }
}
