//! dot brave-settings against scripts/brave-settings.py: the same saved file (byte for
//! byte: it's in the repo), the same policies and missing extensions, and restore leaving
//! the same settings (as JSON: key order doesn't matter to Brave), files and modes. On the
//! made-up profiles of scripts/test-helpers.sh, and, if this computer has Brave Origin, its
//! own profile (only read). (Delete with brave-settings.py.)

use serde_json::Value;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The repo this test runs in. (CARGO_MANIFEST_DIR as the test runs, not env!: a test binary
/// cargo reuses for another copy of the repo would look in that copy, maybe gone by then.)
fn repo() -> PathBuf {
    PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo test sets it")).join("../..")
}

const HOME: &str = "/home/tester";

fn python(args: &[&str]) -> Output {
    Command::new("python3")
        .arg("-I")
        .arg(repo().join("scripts/brave-settings.py"))
        .args(args)
        .env("HOME", HOME)
        .output()
        .unwrap()
}

fn rust(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dot"))
        .arg("brave-settings")
        .args(args)
        .env("HOME", HOME)
        .output()
        .unwrap()
}

/// Both print the same, and both work (or both fail).
fn same_output(args: &[&str]) -> String {
    let (p, r) = (python(args), rust(args));
    let (ps, rs) = (
        String::from_utf8_lossy(&p.stdout),
        String::from_utf8_lossy(&r.stdout),
    );
    assert_eq!(
        r.status.success(),
        p.status.success(),
        "{args:?}\npython: {}\nrust: {}",
        String::from_utf8_lossy(&p.stderr),
        String::from_utf8_lossy(&r.stderr)
    );
    assert_eq!(rs, ps, "{args:?}");
    rs.into_owned()
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Every file under a folder: path → (mode, its JSON if it is some, else its bytes).
fn files(dir: &Path) -> Vec<(String, u32, Result<Value, Vec<u8>>)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            let bytes = std::fs::read(&p).unwrap();
            let json = serde_json::from_slice(&bytes).map_err(|_| bytes);
            let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
            let rel = p.strip_prefix(dir).unwrap().to_string_lossy().into_owned();
            out.push((rel, mode, json));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Restores `saved` into a copy of `before` (a profile folder's parent: Default/ and Local
/// State) with each, then compares everything they left.
fn same_restore(t: &Path, name: &str, saved: &Path, before: Option<&Path>, images: Option<&Path>) {
    let (a, b) = (t.join(format!("{name}-py")), t.join(format!("{name}-rs")));
    for dir in [&a, &b] {
        std::fs::create_dir_all(dir).unwrap();
        if let Some(before) = before {
            let ok = Command::new("cp")
                .arg("-a")
                .arg(format!("{}/.", before.display()))
                .arg(dir)
                .status()
                .unwrap()
                .success();
            assert!(ok);
        }
    }
    let run = |f: fn(&[&str]) -> Output, dir: &Path| {
        let prefs = dir.join("Default/Preferences");
        let mut args = vec![
            "restore".to_owned(),
            saved.to_string_lossy().into_owned(),
            prefs.to_string_lossy().into_owned(),
        ];
        if let Some(i) = images {
            args.push(i.to_string_lossy().into_owned());
        }
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        f(&args)
    };
    let (p, r) = (run(python, &a), run(rust, &b));
    assert_eq!(
        r.status.success(),
        p.status.success(),
        "{name}: {}",
        String::from_utf8_lossy(&r.stderr)
    );
    assert_eq!(files(&b), files(&a), "restore {name}");
}

#[test]
fn the_same_as_brave_settings_py() {
    let t = tempfile::tempdir().unwrap();
    let t = t.path();
    let f = |rel: &str| t.join(rel);
    let p = |path: &Path| path.to_string_lossy().into_owned();

    // A made-up profile: kept settings, things Brave changes by itself, and private parts.
    write(
        &f("brave/Default/Preferences"),
        &format!(
            r#"{{"bookmark_bar": {{"show_on_all_tabs": true, "visibility_state": 0, "rendered_on_ntp_count": 3}},
 "brave": {{"dark_mode": 2, "tabs": {{"vertical_tabs_enabled": true}},
           "new_tab_page": {{"show_clock": true, "p3a_new_tabs_created_daily": [1]}},
           "sidebar": {{"sidebar_show_option": 1, "sidebar_items": [{{"url": "https://secret.example"}}]}}}},
 "download": {{"default_directory": "{HOME}/Downloads/web"}},
 "profile": {{"default_content_setting_values": {{"notifications": 2}},
             "content_settings": {{"exceptions": {{"cookies": {{"https://secret.example,*": {{}}}}}}}}}},
 "signin": {{"allowed": true}}, "brave_sync_v2": {{"seed": "secret-seed"}},
 "webkit": {{"webprefs": {{"default_font_size": 16, "minimum_font_size": 6.5, "fonts": {{"standard": {{"Zyyy": "Röboto 字"}}}}}}}},
 "session": {{"startup_urls": ["https://secret.example"]}}}}"#
        ),
    );
    let saved = same_output(&["save", &p(&f("brave/Default/Preferences"))]);
    write(&f("saved.json"), &saved);
    same_restore(t, "new", &f("saved.json"), None, None);
    write(
        &f("old/Default/Preferences"),
        r#"{"brave": {"dark_mode": 1, "stats": {"x": 1}}, "signin": {"allowed": false}}"#,
    );
    same_restore(t, "old", &f("saved.json"), Some(&f("old")), None);
    write(
        &f("odd.json"),
        r#"{"signin.allowed": true, "brave.dark_mode": 1}"#,
    );
    same_restore(t, "odd", &f("odd.json"), None, None);

    // Search engines, and what opens on start (with a background of your own).
    write(
        &f("search/Default/Preferences"),
        r#"{"brave": {"default_private_search_provider_guid": "485bf7d3-0215-45af-87dc-538868000501"},
 "default_search_provider": {"guid": "485bf7d3-0215-45af-87dc-538868000550"},
 "default_search_provider_data": {"template_url_data": {"short_name": "Brave", "keyword": ":br",
   "url": "https://search.brave.com/search?q={searchTerms}", "suggestions_url": "https://search.brave.com/api/suggest?q={searchTerms}",
   "last_visited": "1", "usage_count": 7}}}"#,
    );
    let search = same_output(&["save", &p(&f("search/Default/Preferences"))]);
    write(&f("search-saved.json"), &search);
    same_output(&["policy", &p(&f("search-saved.json"))]);
    assert_eq!(same_output(&["policy", &p(&f("saved.json"))]), "");
    same_restore(t, "search", &f("search-saved.json"), None, None);
    write(
        &f("none/Default/Preferences"),
        r#"{"brave": {"dark_mode": 1}}"#,
    );
    same_output(&[
        "save",
        &p(&f("none/Default/Preferences")),
        &p(&f("search-saved.json")),
    ]);
    write(
        &f("start/Default/Preferences"),
        r#"{"session": {"restore_on_startup": 4, "startup_urls": ["https://example.org/"]},
 "brave": {"new_tab_page": {"background": {"type": "custom_image", "selected_value": "mine.jpg", "random": false},
                            "custom_background_image_list": ["mine.jpg"]}}}"#,
    );
    let start = same_output(&["save", &p(&f("start/Default/Preferences"))]);
    write(&f("start-saved.json"), &start);
    same_output(&["policy", &p(&f("start-saved.json"))]);
    write(&f("walls/mine.jpg"), "an image");
    same_restore(t, "bg", &f("start-saved.json"), None, Some(&f("walls")));
    std::fs::create_dir_all(f("empty-walls")).unwrap();
    same_restore(
        t,
        "nobg",
        &f("start-saved.json"),
        None,
        Some(&f("empty-walls")),
    );

    // Extensions and themes.
    write(
        &f("ext/Default/Preferences"),
        r#"{"extensions": {"pinned_extensions": ["bbbb"], "settings": {
   "bbbb": {"from_webstore": true, "location": 1, "manifest": {"name": "Bitwarden"}, "preferences": {"secret": "x"}},
   "tttt": {"from_webstore": true, "location": 1, "manifest": {"name": "A Theme", "theme": {"colors": {}}}},
   "cccc": {"from_webstore": false, "location": 5, "manifest": {"name": "Chrome PDF Viewer"}},
   "dddd": {"from_webstore": true, "location": 1, "was_installed_by_default": true, "manifest": {"name": "Default one"}},
   "eeee": {}}},
 "toolbar": {"pinned_actions": ["kActionShowDownloads"]}}"#,
    );
    let ext = same_output(&["save", &p(&f("ext/Default/Preferences"))]);
    write(&f("ext-saved.json"), &ext);
    assert_eq!(
        same_output(&[
            "missing",
            &p(&f("ext-saved.json")),
            &p(&f("start/Default/Preferences"))
        ]),
        "tttt A Theme\nbbbb Bitwarden\n"
    );
    same_output(&[
        "missing",
        &p(&f("ext-saved.json")),
        &p(&f("ext/Default/Preferences")),
    ]);

    // Shields, for every site and for one.
    write(
        &f("shields/Default/Preferences"),
        r#"{"brave": {"cosmetic_filtering_migration": true},
 "profile": {"content_settings": {"exceptions": {
   "shieldsAds": {"*,*": {"last_modified": "1", "setting": 2}, "https://secret.example,*": {"setting": 1}},
   "cosmeticFilteringV2": {"*,*": {"setting": {"cosmeticFilteringV2": 1}}},
   "cookies": {"https://secret.example,*": {"setting": 1}}}}}}"#,
    );
    let shields = same_output(&["save", &p(&f("shields/Default/Preferences"))]);
    write(&f("shields-saved.json"), &shields);
    write(
        &f("shields-old/Default/Preferences"),
        r#"{"profile": {"content_settings": {"exceptions": {"shieldsAds": {"https://mine.example,*": {"setting": 1}}}}}}"#,
    );
    same_restore(
        t,
        "shields",
        &f("shields-saved.json"),
        Some(&f("shields-old")),
        None,
    );

    // Content filtering, in Local State, with the lists' names from Brave's catalog.
    write(
        &f("ls/Default/Preferences"),
        r#"{"brave": {"dark_mode": 1}}"#,
    );
    write(
        &f("ls/Local State"),
        r#"{"os_crypt": {"encrypted_key": "secret-key"}, "profile": {"info_cache": {"Default": {"user_name": "secret@example.org"}}},
 "brave": {"ad_block": {"checked_all_default_regions": true, "cookie_list_setting_touched": true, "debug_mode": true,
   "custom_filters": "||ads.example.org^",
   "regional_filters": {"AAAA": {"enabled": true}, "BBBB": {"enabled": false}},
   "list_subscriptions": {"https://lists.example.org/mine.txt": {"enabled": true, "title": "Mine", "last_update_attempt": "1", "expires": 7}}},
   "stats": {"secret": 1}}}"#,
    );
    let ls = same_output(&["save", &p(&f("ls/Default/Preferences"))]);
    write(&f("ls-saved.json"), &ls);
    write(
        &f("ls2/Local State"),
        r#"{"os_crypt": {"encrypted_key": "kept-key"}, "brave": {"ad_block": {"custom_filters": "old",
   "regional_filters": {"CCCC": {"enabled": true}, "BBBB": {"enabled": true}},
   "list_subscriptions": {"https://lists.example.org/mine.txt": {"enabled": false, "last_update_attempt": "9"}}}}}"#,
    );
    same_restore(t, "ls2", &f("ls-saved.json"), Some(&f("ls2")), None);
    same_restore(t, "ls3", &f("ls-saved.json"), None, None);
    write(
        &f("ls-odd.json"),
        r#"{"local_state": {"os_crypt.encrypted_key": "x", "brave.ad_block.debug_mode": true, "brave.ad_block.custom_filters": "a"}}"#,
    );
    same_restore(t, "ls4", &f("ls-odd.json"), None, None);
    write(
        &f("ls/comp/1.0.1/list_catalog.json"),
        r#"[{"uuid": "AAAA", "title": "Old name"}]"#,
    );
    write(
        &f("ls/comp/1.0.2/list_catalog.json"),
        r#"[{"uuid": "AAAA", "title": "List A", "desc": "x"}, {"uuid": "ZZZZ", "title": "Not on"}]"#,
    );
    let old = std::fs::File::options()
        .write(true)
        .open(f("ls/comp/1.0.1/list_catalog.json"))
        .unwrap();
    old.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3600))
        .unwrap();
    let named = same_output(&["save", &p(&f("ls/Default/Preferences"))]);
    assert!(named.contains("List A"), "{named}");

    // Translation, and the new tab page's shortcuts.
    write(
        &f("tr/Default/Preferences"),
        r#"{"translate_allowlists": {"de": "en"}, "translate_blocked_languages": ["fr"], "translate_recent_target": "en", "translate_site_blocklist_with_time": {"secret.example": "1"}, "translate_accepted_count": {"de": 3}}"#,
    );
    same_output(&["save", &p(&f("tr/Default/Preferences"))]);
    write(
        &f("links/Default/Preferences"),
        r#"{"custom_links": {"initialized": true, "list": [{"isMostVisited": false, "title": "Mine", "url": "https://example.org/"}, {"isMostVisited": true, "title": "From history", "url": "https://secret.example/"}]}}"#,
    );
    same_output(&["save", &p(&f("links/Default/Preferences"))]);

    // The saved file in the repo, as both read it.
    let repo_saved = repo().join("setup/apps/brave-settings.json");
    if repo_saved.exists() {
        same_output(&["policy", &p(&repo_saved)]);
        same_output(&[
            "missing",
            &p(&repo_saved),
            &p(&f("ext/Default/Preferences")),
        ]);
        same_restore(
            t,
            "repo",
            &repo_saved,
            None,
            Some(&repo().join("setup/wallpaper")),
        );
    }
}

/// This computer's own Brave Origin profile, if it has one: saved the same (only read).
#[test]
fn this_computers_profile_saves_the_same() {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let prefs = home.join(".config/BraveSoftware/Brave-Origin/Default/Preferences");
    if !prefs.exists() {
        return;
    }
    let previous = repo().join("setup/apps/brave-settings.json");
    let args = ["save", prefs.to_str().unwrap(), previous.to_str().unwrap()];
    let run = |c: &mut Command| {
        let out = c.args(args).env("HOME", &home).output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let py = run(Command::new("python3")
        .arg("-I")
        .arg(repo().join("scripts/brave-settings.py")));
    let rs = run(Command::new(env!("CARGO_BIN_EXE_dot")).arg("brave-settings"));
    assert_eq!(rs, py);
}
