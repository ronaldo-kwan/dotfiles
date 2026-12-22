//! Saves and puts back Brave Origin's own settings: an allowlist of them, never the rest.
//! (scripts/brave-settings.py did this before the dot app, and tests/brave.rs checks it.)
//!
//! Brave keeps settings in its profile's Preferences file (JSON), together with things that
//! mustn't go in a public repo: your account and sync details, open tabs, and the per-site
//! lists (Shields and permissions for each site you've changed, which amount to part of your
//! browsing history). So only the settings named in [`KEEP`] are saved, and of those, nothing
//! that changes by itself (counters, timestamps, migration markers).
//!
//! - [`save`]: the kept settings, as JSON (setup/apps/brave-settings.json). The saved file
//!   so far keeps its search engine and startup choice when this profile hasn't picked them.
//! - [`restore`]: puts them into the profile, and the content filtering ones into the Local
//!   State file above it (creating either if Brave hasn't run yet). Brave must be closed. A
//!   new tab page background of your own is copied from the images folder (the dotfiles'
//!   setup/wallpaper/). If it isn't there, the background stays Brave's own.
//! - [`missing`]: the saved extensions this profile doesn't have (dot check offers to open
//!   their Chrome Web Store pages).
//! - [`policy`]: the saved search engine and startup choice as Brave policies (recommended:
//!   you can still change them), or nothing if none is saved. dot apps puts them in
//!   /etc/brave/policies/recommended/.
//!
//! Whole groups are saved and put back as Brave wrote them, not single values: Brave works
//! some settings out from others (the bookmarks bar's old on/off from its newer
//! visibility_state), so one changed without the other is undone when Brave starts. Paths
//! inside your home folder are stored as @HOME@.
//!
//! Two settings can't be put back that way: Brave guards them against changes from outside
//! (written in, the search engine is replaced with Google). So the search engine for normal
//! windows is saved as "search_engine" (name, keyword and addresses, as Brave has them) and
//! what Brave opens on start as "startup" (and its pages, if you chose some: those go in the
//! repo, which is public), and both are put back as recommended policies. Brave records
//! neither when only a policy chose it, so a profile without its own choice keeps the saved
//! one. Private windows' engine isn't guarded, so it's an ordinary setting.
//!
//! Shields' levels for every site (trackers and ads: standard or aggressive, and fingerprinting)
//! are kept with the per-site ones, as entries for the pattern "*,*" (every site), so
//! they're saved apart, as "shields": only those entries, never a site's own. Brave clears
//! the ads one on a profile without its migration marker, so that's kept too.
//!
//! Content filtering (brave://settings/shields/filters) isn't in Preferences but in the
//! "Local State" file next to the profile's folder, which Brave shares between profiles and
//! which also holds the key your saved passwords are encrypted with. So only the settings
//! named in [`LOCAL_KEEP`] are read from it and saved apart, as "local_state", and written
//! back into it, leaving the rest as it is: which filter lists are on or off, your own
//! filters (they go in the repo, which is public), and the lists you subscribed to by address
//! (only the address and whether it's on: Brave downloads the list again). Brave keeps a list
//! only by its ID, so each one's name is saved next to it, for you to read: from Brave's list
//! catalog (a file it downloads), or a subscribed list's own title. Restore leaves names out.
//! Developer mode, on the same page, is a profile setting Brave guards like the search
//! engine, so it isn't saved.
//!
//! Extensions (and themes, which are extensions) from the Chrome Web Store are saved as a
//! list of their IDs and names, "extensions", never their data. They aren't installed for
//! you: dot check lists the ones a computer is missing and offers to open their store pages.

use crate::pyjson;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Dotted paths in Preferences: a group (everything under it) or a single setting. Each one
/// was checked to exist in Brave Origin 1.100. Nothing here lists sites, accounts or history.
pub const KEEP: &[&str] = &[
    "bookmark_bar", // show it: always, never, new tab page only
    "brave.always_show_bookmark_bar_on_ntp",
    "brave.dark_mode", // light, dark or the system's
    "browser.theme",   // colour, and its variant
    "brave.tabs",      // vertical tabs and where, hover cards
    "brave.location_bar_is_wide",
    "brave.show_bookmarks_button",
    "brave.show_side_panel_button",
    "brave.sidebar.sidebar_show_option", // (not the sidebar's items, which can be sites)
    "brave.new_tab_page.show_background_image",
    "brave.new_tab_page.show_clock",
    "brave.new_tab_page.show_stats",
    "brave.new_tab_page.background", // Brave's images, a colour, or one of yours
    "brave.new_tab_page.custom_background_image_list", // (file names, the files: restore)
    "brave.enable_window_closing_confirm",
    "brave.enable_closing_last_tab",
    "brave.mru_cycling_enabled",
    "brave.show_fullscreen_reminder",
    "brave.autocomplete_enabled",
    "brave.top_site_suggestions_enabled",
    "brave.omnibox.bookmark_suggestions_enabled",
    "browser.show_home_button",
    "browser.show_forward_button",
    "browser.pin_split_tab_button",
    "toolbar.pinned_actions", // Customize toolbar: what's pinned (downloads...)
    "tab_search.pinned_to_tabstrip",
    "extensions.pinned_extensions", // which extensions' icons are on the toolbar
    "brave.web_view_rounded_corners",
    "ntp.custom_links_visible", // shortcuts on the new tab page
    "ntp.shortcust_visible",    // (Chromium's own spelling)
    "custom_links", // the new tab page's shortcuts you added: their titles and addresses go in the repo (public)
    "homepage_is_newtabpage",
    "browser.enable_spellchecking",
    "spellcheck.dictionaries",
    "spellcheck.use_spelling_service",
    "intl.selected_languages",
    "intl.accept_languages",
    "translate.enabled",
    "translate_allowlists", // always translate these languages (into which)
    "translate_blocked_languages", // never offer to translate these
    "translate_recent_target", // translate into (not the sites never translated)
    "download.prompt_for_download",
    "download.default_directory",
    "https_only_mode_enabled", // always use HTTPS: strict or balanced
    "https_first_balanced_mode_enabled",
    "webkit.webprefs",                            // fonts and font sizes
    "profile.default_content_setting_values",     // the defaults for every site (not per site)
    "brave.cosmetic_filtering_migration",         // (without it Brave clears the ads level below)
    "brave.default_private_search_provider_guid", // private windows' engine (built-in ones have the same ID on every computer)
];

/// The same, in Local State: content filtering (brave://settings/shields/filters).
pub const LOCAL_KEEP: &[&str] = &[
    "brave.ad_block.regional_filters", // filter lists on or off, by Brave's list ID
    "brave.ad_block.custom_filters",   // your own filters, one per line
    "brave.ad_block.list_subscriptions", // lists added by address (address and on/off)
    // Without these Brave thinks it hasn't set up the lists yet, and switches its defaults
    // back on (the ones for your region, the cookie notices and mobile notifications
    // lists), over ones you turned off.
    "brave.ad_block.checked_all_default_regions",
    "brave.ad_block.checked_default_region",
    "brave.ad_block.cookie_list_setting_touched",
    "brave.ad_block.mobile_notifications_list_setting_touched",
];

const LOCAL: &str = "local_state";
const REGIONAL: &str = "brave.ad_block.regional_filters";
const SUBSCRIPTIONS: &str = "brave.ad_block.list_subscriptions";
const SEARCH: &str = "search_engine"; // normal windows' engine: put back as a policy
const SHIELDS: &str = "shields"; // every site's Shields levels: {"<type>": <setting>} for "*,*"
const EVERY_SITE: &str = "*,*";
const EXTENSIONS: &str = "extensions"; // Web Store extensions and themes: IDs and names only
const STARTUP: &str = "startup"; // what opens on start (1 last session, 4 pages, 5 new tab, 6 both)
const BACKGROUND: &str = "brave.new_tab_page.background";
const BACKGROUNDS: &str = "brave.new_tab_page.custom_background_image_list";

/// Inside a kept group: what Brave changes by itself, or what belongs to this computer only.
fn skip(key: &str) -> bool {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(
            r"(^|_)(p3a|time|count|migrat\w*|last|seen|version|window_placement|collapsed_state|uncollapsed_width|width|height)(_|$)",
        )
        .expect("a regex")
    })
    .is_match(key)
}

/// Is it something, as Python's `if v:` sees it?
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn get<'a>(d: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(d, |d, k| d.as_object()?.get(k))
}

fn is_empty_object(v: &Value) -> bool {
    v.as_object().is_some_and(Map::is_empty)
}

fn clean(v: &Value) -> Value {
    match v {
        Value::Object(o) => Value::Object(
            o.iter()
                .filter(|(k, _)| !skip(k))
                .map(|(k, x)| (k.clone(), clean(x)))
                .filter(|(_, x)| !is_empty_object(x))
                .collect(),
        ),
        _ => v.clone(),
    }
}

/// Brave's Local State: in the folder above the profile's (…/Brave-Origin/Local State).
pub fn local_state_file(prefs_file: &Path) -> PathBuf {
    let abs = std::path::absolute(prefs_file).unwrap_or_else(|_| prefs_file.to_path_buf());
    let profile = abs.parent().unwrap_or(Path::new("/"));
    profile
        .parent()
        .unwrap_or(Path::new("/"))
        .join("Local State")
}

/// Brave's filter lists by ID: {ID: name}, from the list catalog Brave downloads (a
/// component folder next to the profile's), or {} if there isn't one yet.
fn list_names(root: &Path) -> Map<String, Value> {
    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    for a in std::fs::read_dir(root).into_iter().flatten().flatten() {
        for b in std::fs::read_dir(a.path()).into_iter().flatten().flatten() {
            let f = b.path().join("list_catalog.json");
            if let Ok(t) = std::fs::metadata(&f).and_then(|m| m.modified())
                && newest.as_ref().is_none_or(|(n, _)| t > *n)
            {
                newest = Some((t, f));
            }
        }
    }
    let Some((_, file)) = newest else {
        return Map::new();
    };
    let Ok(Value::Array(entries)) = read_json(&file) else {
        return Map::new();
    };
    entries
        .iter()
        .filter_map(|e| {
            let uuid = e.get("uuid")?.as_str()?;
            let title = e.get("title")?.as_str()?;
            Some((uuid.to_owned(), Value::String(title.to_owned())))
        })
        .collect()
}

/// The content filtering settings from Local State (see LOCAL_KEEP): each list only as on
/// or off. With names (saving), each list's name too, for you to read. Brave doesn't keep
/// one, so restore leaves it out.
fn filters(local: &Value, names: Option<&Map<String, Value>>) -> Map<String, Value> {
    let mut out = Map::new();
    for path in LOCAL_KEEP {
        let Some(v) = get(local, path) else {
            continue;
        };
        let v = match v {
            Value::Object(o) if *path == REGIONAL || *path == SUBSCRIPTIONS => {
                // (A subscription's other entries are Brave's record of downloading it.)
                let mut lists = Map::new();
                for (key, e) in o {
                    let Some(enabled) = e.get("enabled").and_then(Value::as_bool) else {
                        continue;
                    };
                    let mut entry = Map::new();
                    entry.insert("enabled".into(), Value::Bool(enabled));
                    let name = if *path == REGIONAL {
                        names.and_then(|n| n.get(key))
                    } else {
                        e.get("title")
                    };
                    if names.is_some()
                        && let Some(name) = name.and_then(Value::as_str)
                        && !name.is_empty()
                    {
                        entry.insert("name".into(), Value::String(name.to_owned()));
                    }
                    lists.insert(key.clone(), Value::Object(entry));
                }
                Value::Object(lists)
            }
            Value::Object(_) => clean(v),
            _ => v.clone(),
        };
        out.insert((*path).to_owned(), v);
    }
    out
}

/// v into d, one object inside another: what's saved changes, what's only in d stays (a
/// subscription's download record, a list Brave switched on that wasn't saved).
fn merge(d: &mut Map<String, Value>, v: &Map<String, Value>) {
    for (k, x) in v {
        match (x, d.get_mut(k)) {
            (Value::Object(x), Some(Value::Object(here))) => merge(here, x),
            _ => {
                d.insert(k.clone(), x.clone());
            }
        }
    }
}

/// The object at `key` in d, made (or made an object) if it isn't one.
fn child<'a>(d: &'a mut Map<String, Value>, key: &str) -> &'a mut Map<String, Value> {
    let slot = d
        .entry(key.to_owned())
        .or_insert_with(|| Value::Object(Map::new()));
    if !slot.is_object() {
        *slot = Value::Object(Map::new());
    }
    slot.as_object_mut().expect("an object")
}

/// Sets a dotted path in d. An object merges into the one there (merge) unless told not to.
fn put(d: &mut Map<String, Value>, path: &str, v: &Value, merge_objects: bool) {
    let mut parts: Vec<&str> = path.split('.').collect();
    let last = parts.pop().expect("a path");
    let mut d = d;
    for k in parts {
        d = child(d, k);
    }
    if merge_objects && let (Value::Object(v), Some(Value::Object(here))) = (v, d.get_mut(last)) {
        merge(here, v);
        return;
    }
    d.insert(last.to_owned(), v.clone());
}

fn read_json(file: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))
}

/// Writes JSON as Brave does, readable by you only (both files hold more than settings).
fn write_private(path: &Path, data: &Value) -> Result<(), String> {
    let dir = path.parent().expect("a file's folder");
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    let tmp = PathBuf::from(format!("{}.dotfiles-new", path.display()));
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)
            .map_err(fail)?;
        f.write_all(pyjson::dumps(data, None).as_bytes())
            .map_err(fail)?;
    }
    // (The mode above is only used for a new file.)
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600)).map_err(fail)?;
    std::fs::rename(&tmp, path).map_err(fail)
}

/// Every string (and key) changed by `f`.
fn replace_all(v: &Value, f: &dyn Fn(&str) -> String) -> Value {
    match v {
        Value::String(s) => Value::String(f(s)),
        Value::Array(a) => Value::Array(a.iter().map(|x| replace_all(x, f)).collect()),
        Value::Object(o) => {
            Value::Object(o.iter().map(|(k, x)| (f(k), replace_all(x, f))).collect())
        }
        _ => v.clone(),
    }
}

fn home_out(v: &Value, home: &Path) -> Value {
    replace_all(v, &|s| crate::step::unfill_home(s, home))
}

fn home_in(v: &Value, home: &Path) -> Value {
    replace_all(v, &|s| crate::step::fill_home(s, home))
}

/// The engine picked in Brave's settings, or None if it's Brave's default or a policy's
/// (then Brave records none in the profile).
fn search_engine(prefs: &Value) -> Option<Value> {
    let t = get(prefs, "default_search_provider_data.template_url_data")?.as_object()?;
    let url = t.get("url").filter(|u| truthy(u))?;
    let mut out = Map::new();
    out.insert(
        "name".into(),
        t.get("short_name").cloned().unwrap_or(json!("")),
    );
    out.insert(
        "keyword".into(),
        t.get("keyword").cloned().unwrap_or(json!("")),
    );
    out.insert("url".into(), url.clone());
    if let Some(s) = t.get("suggestions_url").filter(|s| truthy(s)) {
        out.insert("suggest_url".into(), s.clone());
    }
    Some(Value::Object(out))
}

/// What Brave opens on start, if it was picked in its settings (else None).
fn startup(prefs: &Value) -> Option<Value> {
    let mode = get(prefs, "session.restore_on_startup")?;
    let n = mode.as_i64()?;
    let mut out = Map::new();
    out.insert("restore_on_startup".into(), mode.clone());
    if let Some(urls) = get(prefs, "session.startup_urls").filter(|u| truthy(u))
        && (n == 4 || n == 6)
    {
        out.insert("startup_urls".into(), urls.clone());
    }
    Some(Value::Object(out))
}

/// The extensions and themes installed from the Chrome Web Store, sorted by name.
fn extensions(prefs: &Value) -> Vec<Value> {
    let mut out: Vec<(String, String, Value)> = Vec::new();
    let Some(settings) = get(prefs, "extensions.settings").and_then(Value::as_object) else {
        return Vec::new();
    };
    for (id, e) in settings {
        let empty = Value::Object(Map::new());
        let m = e.get("manifest").filter(|m| truthy(m)).unwrap_or(&empty);
        let flag = |k: &str| e.get(k).is_some_and(truthy);
        let Some(name) = m.get("name").filter(|n| truthy(n)) else {
            continue;
        };
        if flag("from_webstore")
            && e.get("location").and_then(Value::as_f64) == Some(1.0)
            && !flag("was_installed_by_default")
            && !flag("was_installed_by_oem")
        {
            let mut item = Map::new();
            item.insert("id".into(), Value::String(id.clone()));
            item.insert("name".into(), name.clone());
            if m.get("theme").is_some() {
                item.insert("theme".into(), Value::Bool(true));
            }
            let sort_name = name.as_str().unwrap_or_default().to_lowercase();
            out.push((sort_name, id.clone(), Value::Object(item)));
        }
    }
    out.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    out.into_iter().map(|(_, _, v)| v).collect()
}

/// The saved extensions this profile doesn't have: (ID, name), in the saved order.
pub fn missing(saved_file: &Path, prefs_file: &Path) -> Result<Vec<(String, String)>, String> {
    let saved = read_json(saved_file)?;
    let have: BTreeSet<String> = if prefs_file.exists() {
        extensions(&read_json(prefs_file)?)
            .iter()
            .filter_map(|e| e.get("id")?.as_str().map(str::to_owned))
            .collect()
    } else {
        BTreeSet::new()
    };
    let list = saved
        .get(EXTENSIONS)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    Ok(list
        .iter()
        .filter_map(|e| {
            let id = e.get("id")?.as_str()?;
            let name = e.get("name")?.as_str()?;
            (!have.contains(id)).then(|| (id.to_owned(), name.to_owned()))
        })
        .collect())
}

/// The kept settings of a profile, as the saved file's text (setup/apps/brave-settings.json).
/// `previous`: the saved file so far, whose search engine and startup choice stay when this
/// profile hasn't picked its own.
pub fn save(prefs_file: &Path, previous: Option<&Path>, home: &Path) -> Result<String, String> {
    let prefs = read_json(prefs_file)?;
    let previous = match previous {
        Some(p) if p.exists() => read_json(p)?,
        _ => Value::Object(Map::new()),
    };
    let mut kept = Map::new();
    // Picked here, or else the one saved before (Brave records none a policy chose)
    for (key, value) in [(SEARCH, search_engine(&prefs)), (STARTUP, startup(&prefs))] {
        let value = value.or_else(|| previous.get(key).cloned());
        if let Some(v) = value.filter(truthy) {
            kept.insert(key.into(), v);
        }
    }
    let mut shields = Map::new();
    if let Some(ex) = get(&prefs, "profile.content_settings.exceptions").and_then(Value::as_object)
    {
        for (t, e) in ex {
            if let Some(setting) = e
                .get(EVERY_SITE)
                .and_then(Value::as_object)
                .and_then(|s| s.get("setting"))
            {
                shields.insert(t.clone(), setting.clone());
            }
        }
    }
    if !shields.is_empty() {
        kept.insert(SHIELDS.into(), Value::Object(shields));
    }
    let exts = extensions(&prefs);
    if !exts.is_empty() {
        kept.insert(EXTENSIONS.into(), Value::Array(exts));
    }
    let local_file = local_state_file(prefs_file);
    if local_file.exists() {
        let names = list_names(local_file.parent().expect("a folder"));
        let local = filters(&read_json(&local_file)?, Some(&names));
        if !local.is_empty() {
            kept.insert(LOCAL.into(), Value::Object(local));
        }
    }
    for path in KEEP {
        let Some(v) = get(&prefs, path) else {
            continue;
        };
        let mut v = clean(v);
        if *path == "custom_links"
            && let Some(list) = v.get_mut("list").and_then(Value::as_array_mut)
        {
            // Only shortcuts you added: one Brave filled in from your history isn't saved
            list.retain(|x| {
                x.as_object()
                    .is_some_and(|o| !o.get("isMostVisited").is_some_and(truthy))
            });
        }
        if !is_empty_object(&v) {
            // (a group with nothing left but counters and the like isn't)
            kept.insert((*path).to_owned(), v);
        }
    }
    Ok(pyjson::dumps(&home_out(&Value::Object(kept), home), Some(1)) + "\n")
}

/// [`save`] for the saved file, as dot push does it: a saved extension this Brave never had
/// stays on the list (they're added by hand, so a new computer doesn't have them for a while).
/// One that was here and is gone, you removed: it leaves the list. `had` is the file that
/// remembers which were here: their IDs, a line each.
pub fn save_here(
    prefs_file: &Path,
    saved_file: &Path,
    had: &Path,
    home: &Path,
) -> Result<String, String> {
    let text = save(prefs_file, Some(saved_file), home)?;
    let Ok(Value::Object(mut kept)) = serde_json::from_str(&text) else {
        return Ok(text);
    };
    let list = |v: Option<&Value>| v.and_then(Value::as_array).cloned().unwrap_or_default();
    let id = |e: &Value| {
        let id = e.get("id").and_then(Value::as_str);
        id.unwrap_or_default().to_owned()
    };
    let ids = |l: &[Value]| l.iter().map(id).collect::<BTreeSet<String>>();
    let saved = read_json(saved_file).unwrap_or_default();
    let saved = list(saved.get(EXTENSIONS));
    let mut all = list(kept.get(EXTENSIONS));
    let here = ids(&all);
    let before = std::fs::read_to_string(had).unwrap_or_default();
    let was: BTreeSet<String> = before.lines().map(str::to_owned).collect();
    all.extend(
        saved
            .iter()
            .filter(|e| !here.contains(&id(e)) && !was.contains(&id(e)))
            .cloned(),
    );
    all.sort_by_key(|e| {
        let name = e.get("name").and_then(Value::as_str).unwrap_or_default();
        (name.to_lowercase(), id(e))
    });
    // (One you removed is remembered until it's off the list: a look mustn't forget it.)
    let on_the_list = ids(&saved);
    let now: String = was
        .iter()
        .filter(|i| on_the_list.contains(*i))
        .chain(&here)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|i| format!("{i}\n"))
        .collect();
    if now != before {
        let _ = std::fs::create_dir_all(had.parent().expect("a folder"));
        let _ = std::fs::write(had, now);
    }
    if !all.is_empty() {
        kept.insert(EXTENSIONS.into(), Value::Array(all));
    }
    Ok(pyjson::dumps(&Value::Object(kept), Some(1)) + "\n")
}

/// Copies a new tab page background of your own into the profile, from images_dir. Drops
/// the background settings when its image isn't there (Brave would show nothing): then a
/// line saying so.
fn own_background(
    saved: &mut Map<String, Value>,
    images_dir: Option<&Path>,
    profile_dir: &Path,
) -> Result<Option<String>, String> {
    let bg = saved.get(BACKGROUND).cloned().unwrap_or(json!({}));
    let names: Vec<Value> = saved
        .get(BACKGROUNDS)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let custom = bg.get("type").and_then(Value::as_str) == Some("custom_image");
    if !custom && names.is_empty() {
        return Ok(None);
    }
    let mut wanted: BTreeSet<String> = names
        .iter()
        .filter_map(|n| n.as_str().map(str::to_owned))
        .collect();
    let selected = bg
        .get("selected_value")
        .and_then(Value::as_str)
        .map(str::to_owned);
    if custom && let Some(s) = &selected {
        wanted.insert(s.clone());
    }
    let mut have = BTreeSet::new();
    for name in wanted.iter().filter(|n| !n.is_empty()) {
        let base = Path::new(name).file_name().unwrap_or_default();
        let dst = profile_dir.join("sanitized_background_images").join(base);
        let src = images_dir.map(|d| d.join(base));
        if dst.exists() {
            have.insert(name.clone());
        } else if let Some(src) = src.filter(|s| s.is_file()) {
            let bytes = std::fs::read(&src).map_err(|e| format!("{}: {e}", src.display()))?;
            let dir = dst.parent().expect("a folder");
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)
                .map_err(|e| format!("{}: {e}", dir.display()))?;
            use std::io::Write;
            std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&dst)
                .and_then(|mut f| f.write_all(&bytes))
                .map_err(|e| format!("{}: {e}", dst.display()))?;
            have.insert(name.clone());
        }
    }
    let kept: Vec<Value> = names
        .into_iter()
        .filter(|n| n.as_str().is_some_and(|s| have.contains(s)))
        .collect();
    saved.insert(BACKGROUNDS.into(), Value::Array(kept));
    if custom && !selected.as_ref().is_some_and(|s| have.contains(s)) {
        saved.remove(BACKGROUND);
        let shown = images_dir
            .map(|d| d.display().to_string())
            .unwrap_or_default();
        return Ok(Some(format!(
            "{} isn't in {shown}, so the new tab page keeps Brave's background",
            selected.unwrap_or_default()
        )));
    }
    Ok(None)
}

/// Puts the saved settings back into a profile (Brave must be closed). Returns a line to
/// show, if something couldn't be (a background image that isn't there).
pub fn restore(
    saved_file: &Path,
    prefs_file: &Path,
    images_dir: Option<&Path>,
    home: &Path,
) -> Result<Option<String>, String> {
    let Value::Object(mut saved) = home_in(&read_json(saved_file)?, home) else {
        return Err(format!(
            "{}: not a saved settings file",
            saved_file.display()
        ));
    };
    let profile_dir = prefs_file.parent().expect("a profile folder");
    let said = own_background(&mut saved, images_dir, profile_dir)?;
    let mut prefs = if prefs_file.exists() {
        match read_json(prefs_file)? {
            Value::Object(o) => o,
            _ => Map::new(),
        }
    } else {
        Map::new()
    };
    for (path, v) in &saved {
        if !KEEP.contains(&path.as_str()) {
            continue; // a saved file is only trusted for the settings named here
        }
        let mut parts: Vec<&str> = path.split('.').collect();
        let last = parts.pop().expect("a path");
        let mut d = &mut prefs;
        for k in parts {
            d = child(d, k);
        }
        match (v, d.get_mut(last)) {
            // a group: its saved settings, keeping what Brave adds itself
            (Value::Object(v), Some(Value::Object(here))) => {
                for (k, x) in v {
                    here.insert(k.clone(), x.clone());
                }
            }
            _ => {
                d.insert(last.to_owned(), v.clone());
            }
        }
    }
    let shields = saved
        .get(SHIELDS)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if !shields.is_empty() {
        // only the "*,*" entries: a site's own stay as they are
        let ex = child(
            child(child(&mut prefs, "profile"), "content_settings"),
            "exceptions",
        );
        for (t, setting) in &shields {
            child(ex, t).insert(EVERY_SITE.into(), json!({ "setting": setting }));
        }
        if shields.contains_key("cosmeticFilteringV2") {
            child(&mut prefs, "brave").insert("cosmetic_filtering_migration".into(), json!(true));
        }
    }
    write_private(prefs_file, &Value::Object(prefs))?;
    // Content filtering, into Local State (created if Brave hasn't run yet): only the
    // settings named in LOCAL_KEEP, and only as filters() would save them.
    let local_saved = saved
        .get(LOCAL)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut as_local = Map::new();
    for path in LOCAL_KEEP {
        if let Some(v) = local_saved.get(*path) {
            put(&mut as_local, path, v, false);
        }
    }
    let wanted = filters(&Value::Object(as_local), None);
    if !wanted.is_empty() {
        let local_file = local_state_file(prefs_file);
        let mut local = if local_file.exists() {
            match read_json(&local_file)? {
                Value::Object(o) => o,
                _ => Map::new(),
            }
        } else {
            Map::new()
        };
        for (path, v) in &wanted {
            put(&mut local, path, v, true);
        }
        write_private(&local_file, &Value::Object(local))?;
    }
    Ok(said)
}

/// The saved search engine and startup choice as Brave's recommended policies (the file's
/// text), or None if none is saved.
pub fn policy(saved_file: &Path) -> Result<Option<String>, String> {
    let saved = read_json(saved_file)?;
    let mut out = Map::new();
    let field = |v: &Value, k: &str| {
        v.get(k)
            .cloned()
            .ok_or_else(|| format!("{}: {k} is missing", saved_file.display()))
    };
    if let Some(engine) = saved.get(SEARCH).filter(|e| truthy(e)) {
        out.insert("DefaultSearchProviderEnabled".into(), json!(true));
        out.insert("DefaultSearchProviderName".into(), field(engine, "name")?);
        out.insert(
            "DefaultSearchProviderKeyword".into(),
            field(engine, "keyword")?,
        );
        out.insert(
            "DefaultSearchProviderSearchURL".into(),
            field(engine, "url")?,
        );
        if let Some(s) = engine.get("suggest_url").filter(|s| truthy(s)) {
            out.insert("DefaultSearchProviderSuggestURL".into(), s.clone());
        }
    }
    if let Some(start) = saved.get(STARTUP).filter(|s| truthy(s)) {
        out.insert(
            "RestoreOnStartup".into(),
            field(start, "restore_on_startup")?,
        );
        if let Some(urls) = start.get("startup_urls").filter(|u| truthy(u)) {
            out.insert("RestoreOnStartupURLs".into(), urls.clone());
        }
    }
    if out.is_empty() {
        return Ok(None);
    }
    Ok(Some(pyjson::dumps(&Value::Object(out), Some(2)) + "\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_brave_changes_by_itself_is_skipped() {
        for k in [
            "p3a_new_tabs",
            "last_visited",
            "usage_count",
            "window_placement",
            "migrated",
            "width",
        ] {
            assert!(skip(k), "{k}");
        }
        for k in [
            "dark_mode",
            "show_clock",
            "vertical_tabs_enabled",
            "countries",
        ] {
            assert!(!skip(k), "{k}");
        }
    }
}
