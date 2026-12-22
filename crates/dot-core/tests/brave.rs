//! Brave Origin's own settings (dot_core::brave), on made-up profiles: what's saved and
//! what isn't, putting them back into new and existing profiles, the search engine and
//! start choice as policies, extensions, Shields, and content filtering in Local State.
//! (scripts/test-helpers.sh checked brave-settings.py the same way, and parity_brave.rs
//! compared the two, byte for byte, before the script went.)

use dot_core::brave;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

const HOME: &str = "/home/tester";

fn home() -> PathBuf {
    PathBuf::from(HOME)
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn read(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// Saves a profile's settings into `out`, and returns them.
fn save(prefs: &Path, previous: Option<&Path>, out: &Path) -> Value {
    let text = brave::save(prefs, previous, &home()).unwrap();
    write(out, &text);
    serde_json::from_str(&text).unwrap()
}

fn restore(saved: &Path, prefs: &Path, images: Option<&Path>) -> Option<String> {
    brave::restore(saved, prefs, images, &home()).unwrap()
}

fn policy(saved: &Path) -> Option<Value> {
    brave::policy(saved)
        .unwrap()
        .map(|p| serde_json::from_str(&p).unwrap())
}

#[test]
fn keeps_the_allowlist_and_puts_it_back() {
    let t = tempfile::tempdir().unwrap();
    let f = |rel: &str| t.path().join(rel);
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
 "session": {{"startup_urls": ["https://secret.example"]}}}}"#
        ),
    );
    let d = save(&f("brave/Default/Preferences"), None, &f("saved.json"));
    let text = std::fs::read_to_string(f("saved.json")).unwrap();
    // The allowlisted settings, and not counters, sites, sync or account details.
    assert_eq!(d["brave.dark_mode"], 2);
    assert_eq!(d["brave.tabs"], json!({"vertical_tabs_enabled": true}));
    assert_eq!(
        d["bookmark_bar"],
        json!({"show_on_all_tabs": true, "visibility_state": 0})
    );
    assert_eq!(d["brave.sidebar.sidebar_show_option"], 1);
    assert_eq!(d["brave.new_tab_page.show_clock"], true);
    assert_eq!(
        d["profile.default_content_setting_values"],
        json!({"notifications": 2})
    );
    for gone in [
        "rendered_on_ntp",
        "p3a",
        "secret",
        "sync",
        "signin",
        "exceptions",
    ] {
        assert!(!text.contains(gone), "{gone}");
    }
    // The home folder as @HOME@.
    assert!(text.contains("\"@HOME@/Downloads/web\""));

    // Into a profile Brave hasn't made yet.
    let new = f("new/Default/Preferences");
    restore(&f("saved.json"), &new, None);
    let d = read(&new);
    assert_eq!(d["brave"]["dark_mode"], 2);
    assert_eq!(d["bookmark_bar"]["visibility_state"], 0);
    assert_eq!(
        d["download"]["default_directory"],
        format!("{HOME}/Downloads/web")
    );
    // Into one Brave already has: its other parts stay.
    let old = f("old.json");
    write(
        &old,
        r#"{"brave": {"dark_mode": 1, "stats": {"x": 1}}, "signin": {"allowed": false}}"#,
    );
    restore(&f("saved.json"), &old, None);
    let d = read(&old);
    assert_eq!(d["brave"]["dark_mode"], 2);
    assert_eq!(d["brave"]["stats"], json!({"x": 1}));
    assert_eq!(d["signin"], json!({"allowed": false}));
    // Only allowlisted settings from a saved file.
    write(
        &f("odd.json"),
        r#"{"signin.allowed": true, "brave.dark_mode": 1}"#,
    );
    restore(&f("odd.json"), &f("odd-prefs.json"), None);
    assert_eq!(
        read(&f("odd-prefs.json")),
        json!({"brave": {"dark_mode": 1}})
    );
    // Readable by you only.
    assert_eq!((mode(&old), mode(&new)), (0o600, 0o600));
    // No saved content filtering: no Local State.
    assert!(!f("new/Local State").exists());
    // Saved, put back and saved again: the same.
    let again = brave::save(&new, None, &home()).unwrap();
    assert_eq!(again, std::fs::read_to_string(f("saved.json")).unwrap());
}

#[test]
fn search_engine_and_start_choice_become_policies() {
    let t = tempfile::tempdir().unwrap();
    let f = |rel: &str| t.path().join(rel);
    write(
        &f("search.json"),
        r#"{"brave": {"default_private_search_provider_guid": "485bf7d3-0215-45af-87dc-538868000501"},
 "default_search_provider": {"guid": "485bf7d3-0215-45af-87dc-538868000550"},
 "default_search_provider_data": {"template_url_data": {"short_name": "Brave", "keyword": ":br",
   "url": "https://search.brave.com/search?q={searchTerms}", "suggestions_url": "https://search.brave.com/api/suggest?q={searchTerms}",
   "last_visited": "1", "usage_count": 7}}}"#,
    );
    let d = save(&f("search.json"), None, &f("search-saved.json"));
    // Private windows' engine: an ordinary setting.
    assert_eq!(
        d["brave.default_private_search_provider_guid"],
        "485bf7d3-0215-45af-87dc-538868000501"
    );
    // Normal windows' engine: name, keyword and addresses only.
    assert_eq!(
        d["search_engine"],
        json!({"name": "Brave", "keyword": ":br", "url": "https://search.brave.com/search?q={searchTerms}",
               "suggest_url": "https://search.brave.com/api/suggest?q={searchTerms}"})
    );
    let p = policy(&f("search-saved.json")).unwrap();
    assert_eq!(p["DefaultSearchProviderName"], "Brave");
    assert_eq!(p["DefaultSearchProviderEnabled"], true);
    assert!(
        p["DefaultSearchProviderSearchURL"]
            .as_str()
            .unwrap()
            .starts_with("https://search.brave.com/")
    );
    // Never written into Brave's settings (Brave would replace it).
    restore(&f("search-saved.json"), &f("search-restored.json"), None);
    let r = read(&f("search-restored.json"));
    for k in [
        "default_search_provider_data",
        "default_search_provider",
        "search_engine",
    ] {
        assert!(r.get(k).is_none(), "{k}");
    }
    assert!(
        r["brave"]["default_private_search_provider_guid"]
            .as_str()
            .unwrap()
            .ends_with("501")
    );
    // A profile that picked none keeps the saved engine.
    write(&f("none-picked.json"), r#"{"brave": {"dark_mode": 1}}"#);
    let kept = save(
        &f("none-picked.json"),
        Some(&f("search-saved.json")),
        &f("x.json"),
    );
    assert_eq!(kept["search_engine"]["name"], "Brave");
    // No saved engine, no policy.
    write(&f("plain.json"), r#"{"brave.dark_mode": 2}"#);
    assert_eq!(policy(&f("plain.json")), None);

    // What opens on start, with a background of your own.
    write(
        &f("start.json"),
        r#"{"session": {"restore_on_startup": 4, "startup_urls": ["https://example.org/"]},
 "brave": {"new_tab_page": {"background": {"type": "custom_image", "selected_value": "mine.jpg", "random": false},
                            "custom_background_image_list": ["mine.jpg"]}}}"#,
    );
    let d = save(&f("start.json"), None, &f("start-saved.json"));
    assert_eq!(
        d["startup"],
        json!({"restore_on_startup": 4, "startup_urls": ["https://example.org/"]})
    );
    assert_eq!(
        d["brave.new_tab_page.background"]["selected_value"],
        "mine.jpg"
    );
    assert_eq!(
        policy(&f("start-saved.json")).unwrap(),
        json!({"RestoreOnStartup": 4, "RestoreOnStartupURLs": ["https://example.org/"]})
    );
    let kept = save(
        &f("none-picked.json"),
        Some(&f("start-saved.json")),
        &f("y.json"),
    );
    assert_eq!(kept["startup"]["restore_on_startup"], 4);
    // The image copied into the profile from the wallpapers, readable by you only.
    write(&f("walls/mine.jpg"), "an image");
    let bg = f("bg/Default/Preferences");
    assert_eq!(
        restore(&f("start-saved.json"), &bg, Some(&f("walls"))),
        None
    );
    let image = f("bg/Default/sanitized_background_images/mine.jpg");
    assert_eq!(std::fs::read_to_string(&image).unwrap(), "an image");
    assert_eq!(mode(&image), 0o600);
    let d = read(&bg);
    assert_eq!(
        d["brave"]["new_tab_page"]["background"]["selected_value"],
        "mine.jpg"
    );
    assert_eq!(
        d["brave"]["new_tab_page"]["custom_background_image_list"],
        json!(["mine.jpg"])
    );
    assert!(d.get("session").is_none());
    // Without the image, the background stays Brave's (and it says so).
    std::fs::create_dir_all(f("empty-walls")).unwrap();
    let nobg = f("nobg/Default/Preferences");
    let said = restore(&f("start-saved.json"), &nobg, Some(&f("empty-walls")));
    assert!(said.is_some_and(|s| s.contains("mine.jpg")));
    let d = read(&nobg);
    assert!(d["brave"]["new_tab_page"].get("background").is_none());
    assert_eq!(
        d["brave"]["new_tab_page"]["custom_background_image_list"],
        json!([])
    );
}

#[test]
fn extensions_by_name_never_their_data() {
    let t = tempfile::tempdir().unwrap();
    let f = |rel: &str| t.path().join(rel);
    write(
        &f("ext.json"),
        r#"{"extensions": {"pinned_extensions": ["bbbb"], "settings": {
   "bbbb": {"from_webstore": true, "location": 1, "manifest": {"name": "Bitwarden"}, "preferences": {"secret": "x"}},
   "tttt": {"from_webstore": true, "location": 1, "manifest": {"name": "A Theme", "theme": {"colors": {}}}},
   "cccc": {"from_webstore": false, "location": 5, "manifest": {"name": "Chrome PDF Viewer"}},
   "dddd": {"from_webstore": true, "location": 1, "was_installed_by_default": true, "manifest": {"name": "Default one"}},
   "eeee": {}}},
 "toolbar": {"pinned_actions": ["kActionShowDownloads"]}}"#,
    );
    let d = save(&f("ext.json"), None, &f("ext-saved.json"));
    assert_eq!(
        d["extensions"],
        json!([{"id": "tttt", "name": "A Theme", "theme": true}, {"id": "bbbb", "name": "Bitwarden"}])
    );
    assert_eq!(d["toolbar.pinned_actions"], json!(["kActionShowDownloads"]));
    assert_eq!(d["extensions.pinned_extensions"], json!(["bbbb"]));
    assert!(
        !std::fs::read_to_string(f("ext-saved.json"))
            .unwrap()
            .contains("secret")
    );
    write(&f("none.json"), r#"{"brave": {"dark_mode": 1}}"#);
    let missing = brave::missing(&f("ext-saved.json"), &f("none.json")).unwrap();
    assert_eq!(
        missing,
        [
            ("tttt".to_owned(), "A Theme".to_owned()),
            ("bbbb".to_owned(), "Bitwarden".to_owned())
        ]
    );
    assert!(
        brave::missing(&f("ext-saved.json"), &f("ext.json"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn shields_for_every_site_not_one() {
    let t = tempfile::tempdir().unwrap();
    let f = |rel: &str| t.path().join(rel);
    write(
        &f("shields.json"),
        r#"{"brave": {"cosmetic_filtering_migration": true},
 "profile": {"content_settings": {"exceptions": {
   "shieldsAds": {"*,*": {"last_modified": "1", "setting": 2}, "https://secret.example,*": {"setting": 1}},
   "cosmeticFilteringV2": {"*,*": {"setting": {"cosmeticFilteringV2": 1}}},
   "cookies": {"https://secret.example,*": {"setting": 1}}}}}}"#,
    );
    let d = save(&f("shields.json"), None, &f("shields-saved.json"));
    assert_eq!(
        d["shields"],
        json!({"cosmeticFilteringV2": {"cosmeticFilteringV2": 1}, "shieldsAds": 2})
    );
    assert_eq!(d["brave.cosmetic_filtering_migration"], true);
    assert!(
        !std::fs::read_to_string(f("shields-saved.json"))
            .unwrap()
            .contains("secret")
    );
    write(
        &f("shields-old.json"),
        r#"{"profile": {"content_settings": {"exceptions": {"shieldsAds": {"https://mine.example,*": {"setting": 1}}}}}}"#,
    );
    restore(&f("shields-saved.json"), &f("shields-old.json"), None);
    let d = read(&f("shields-old.json"));
    let ex = &d["profile"]["content_settings"]["exceptions"];
    assert_eq!(
        ex["shieldsAds"],
        json!({"https://mine.example,*": {"setting": 1}, "*,*": {"setting": 2}})
    );
    assert_eq!(
        ex["cosmeticFilteringV2"]["*,*"],
        json!({"setting": {"cosmeticFilteringV2": 1}})
    );
    assert_eq!(d["brave"]["cosmetic_filtering_migration"], true);
}

#[test]
fn content_filtering_in_local_state() {
    let t = tempfile::tempdir().unwrap();
    let f = |rel: &str| t.path().join(rel);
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
    let d = save(&f("ls/Default/Preferences"), None, &f("ls-saved.json"));
    assert_eq!(
        d["local_state"],
        json!({"brave.ad_block.checked_all_default_regions": true, "brave.ad_block.cookie_list_setting_touched": true,
               "brave.ad_block.custom_filters": "||ads.example.org^",
               "brave.ad_block.regional_filters": {"AAAA": {"enabled": true}, "BBBB": {"enabled": false}},
               "brave.ad_block.list_subscriptions": {"https://lists.example.org/mine.txt": {"enabled": true, "name": "Mine"}}})
    );
    let text = std::fs::read_to_string(f("ls-saved.json")).unwrap();
    for gone in ["secret", "debug_mode", "last_update", "title"] {
        assert!(!text.contains(gone), "{gone}");
    }
    // Into a Local State Brave already has: its other parts, and a subscription's download
    // record, stay.
    write(
        &f("ls2/Local State"),
        r#"{"os_crypt": {"encrypted_key": "kept-key"}, "brave": {"ad_block": {"custom_filters": "old",
   "regional_filters": {"CCCC": {"enabled": true}, "BBBB": {"enabled": true}},
   "list_subscriptions": {"https://lists.example.org/mine.txt": {"enabled": false, "last_update_attempt": "9"}}}}}"#,
    );
    restore(&f("ls-saved.json"), &f("ls2/Default/Preferences"), None);
    let d = read(&f("ls2/Local State"));
    let ab = &d["brave"]["ad_block"];
    assert_eq!(d["os_crypt"], json!({"encrypted_key": "kept-key"}));
    assert_eq!(ab["custom_filters"], "||ads.example.org^");
    assert_eq!(
        ab["regional_filters"],
        json!({"AAAA": {"enabled": true}, "BBBB": {"enabled": false}, "CCCC": {"enabled": true}})
    );
    assert_eq!(
        ab["list_subscriptions"],
        json!({"https://lists.example.org/mine.txt": {"enabled": true, "last_update_attempt": "9"}})
    );
    assert_eq!(ab["checked_all_default_regions"], true);
    assert_eq!(mode(&f("ls2/Local State")), 0o600);
    // One Brave hasn't made yet.
    restore(&f("ls-saved.json"), &f("ls3/Default/Preferences"), None);
    assert_eq!(
        read(&f("ls3/Local State"))["brave"]["ad_block"]["custom_filters"],
        "||ads.example.org^"
    );
    // Only allowlisted Local State settings from a saved file.
    write(
        &f("ls-odd.json"),
        r#"{"local_state": {"os_crypt.encrypted_key": "x", "brave.ad_block.debug_mode": true, "brave.ad_block.custom_filters": "a"}}"#,
    );
    restore(&f("ls-odd.json"), &f("ls4/Default/Preferences"), None);
    assert_eq!(
        read(&f("ls4/Local State")),
        json!({"brave": {"ad_block": {"custom_filters": "a"}}})
    );
    // Saved, put back and saved again: the same, less the names (a subscription's comes
    // back once Brave downloads it again).
    let again: Value =
        serde_json::from_str(&brave::save(&f("ls3/Default/Preferences"), None, &home()).unwrap())
            .unwrap();
    let mut want = read(&f("ls-saved.json"));
    for lists in want["local_state"].as_object_mut().unwrap().values_mut() {
        if let Some(o) = lists.as_object_mut() {
            for e in o.values_mut() {
                e.as_object_mut().unwrap().remove("name");
            }
        }
    }
    assert_eq!(again, want);

    // Names: from Brave's list catalog (the newest, if there are two).
    write(
        &f("ls/comp/1.0.1/list_catalog.json"),
        r#"[{"uuid": "AAAA", "title": "Old name"}]"#,
    );
    write(
        &f("ls/comp/1.0.2/list_catalog.json"),
        r#"[{"uuid": "AAAA", "title": "List A", "desc": "x"}, {"uuid": "ZZZZ", "title": "Not on"}]"#,
    );
    std::fs::File::options()
        .write(true)
        .open(f("ls/comp/1.0.1/list_catalog.json"))
        .unwrap()
        .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3600))
        .unwrap();
    let d = save(&f("ls/Default/Preferences"), None, &f("ls-named.json"));
    assert_eq!(
        d["local_state"]["brave.ad_block.regional_filters"],
        json!({"AAAA": {"enabled": true, "name": "List A"}, "BBBB": {"enabled": false}})
    );
    // And the names left out when putting them back.
    restore(&f("ls-named.json"), &f("ls5/Default/Preferences"), None);
    let ab = &read(&f("ls5/Local State"))["brave"]["ad_block"];
    assert_eq!(
        ab["regional_filters"],
        json!({"AAAA": {"enabled": true}, "BBBB": {"enabled": false}})
    );
    assert_eq!(
        ab["list_subscriptions"],
        json!({"https://lists.example.org/mine.txt": {"enabled": true}})
    );
}

#[test]
fn translation_and_shortcuts_without_history() {
    let t = tempfile::tempdir().unwrap();
    let f = |rel: &str| t.path().join(rel);
    write(
        &f("tr.json"),
        r#"{"translate_allowlists": {"de": "en"}, "translate_blocked_languages": ["fr"], "translate_recent_target": "en", "translate_site_blocklist_with_time": {"secret.example": "1"}, "translate_accepted_count": {"de": 3}}"#,
    );
    assert_eq!(
        save(&f("tr.json"), None, &f("tr-saved.json")),
        json!({"translate_allowlists": {"de": "en"}, "translate_blocked_languages": ["fr"], "translate_recent_target": "en"})
    );
    write(
        &f("links.json"),
        r#"{"custom_links": {"initialized": true, "list": [{"isMostVisited": false, "title": "Mine", "url": "https://example.org/"}, {"isMostVisited": true, "title": "From history", "url": "https://secret.example/"}]}}"#,
    );
    assert_eq!(
        save(&f("links.json"), None, &f("links-saved.json"))["custom_links"],
        json!({"initialized": true, "list": [{"isMostVisited": false, "title": "Mine", "url": "https://example.org/"}]})
    );
}

#[test]
fn the_saved_file_in_the_repo_saves_back_the_same() {
    // The repo's own saved file, written back as the app writes it: byte for byte (so dot
    // push doesn't change it for nothing).
    let repo = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo test sets it"))
        .join("../..");
    let saved = repo.join("setup/apps/brave-settings.json");
    let text = std::fs::read_to_string(&saved).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(dot_core::pyjson::dumps(&v, Some(1)) + "\n", text);
}

/// Saving from a computer that doesn't have a saved extension yet keeps it on the list (once,
/// it left it for every computer). Removing one here takes it off.
#[test]
fn an_extension_leaves_the_list_only_when_its_removed_here() {
    let t = tempfile::tempdir().unwrap();
    let f = |rel: &str| t.path().join(rel);
    let (prefs, saved, had) = (f("p/Default/Preferences"), f("saved.json"), f("state/had"));
    let brave_has = |ids: &[&str]| {
        let all: serde_json::Map<String, Value> = ids
            .iter()
            .map(|i| {
                let e = json!({"from_webstore": true, "location": 1, "manifest": {"name": i}});
                ((*i).to_owned(), e)
            })
            .collect();
        write(
            &prefs,
            &json!({"extensions": {"settings": all}}).to_string(),
        );
    };
    let look = || brave::save_here(&prefs, &saved, &had, &home()).unwrap();
    let ids = |text: &str| -> Vec<String> {
        let v: Value = serde_json::from_str(text).unwrap();
        let list = v["extensions"].as_array().cloned().unwrap_or_default();
        list.iter()
            .map(|e| e["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let list = |ids: &[&str]| {
        let all: Vec<Value> = ids.iter().map(|i| json!({"id": i, "name": i})).collect();
        write(&saved, &json!({"extensions": all}).to_string());
    };
    list(&["aa", "cc"]);
    brave_has(&["bb"]);
    assert_eq!(ids(&look()), ["aa", "bb", "cc"]);
    write(&saved, &look());
    // Added from the list, then removed: off it, however often dot looks before the save.
    brave_has(&["aa", "bb"]);
    write(&saved, &look());
    brave_has(&["bb"]);
    for _ in 0..3 {
        assert_eq!(ids(&look()), ["bb", "cc"]);
    }
    write(&saved, &look());
    assert_eq!(ids(&look()), ["bb", "cc"]);
    // Another computer still wants it: it stays.
    list(&["aa", "bb", "cc"]);
    assert_eq!(ids(&look()), ["aa", "bb", "cc"]);
}
