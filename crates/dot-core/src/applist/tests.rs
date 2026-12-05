use super::*;
use proptest::prelude::*;
use std::collections::BTreeMap;

const UBUNTU_IDS: [&str; 4] = ["vlc", "gimp", "gnome-tweaks", "mytool"];
const FLATPAK_IDS: [&str; 3] = [
    "org.gnome.Boxes",
    "com.discordapp.Discord",
    "md.obsidian.Obsidian",
];
const MAKERS: [&str; 3] = ["app:chrome", "app:steam", "app:protonvpn"];

/// One Ubuntu package on the made-up computer.
#[derive(Debug, Clone)]
struct Deb {
    /// 0 not in the list, 1 saved, 2 saved with a comment, 3 "-name".
    listed: u8,
    installed: bool,
    by_hand: bool,
    ubuntus: bool,
    removed: bool,
    desktop: bool,
}

#[derive(Debug, Clone)]
struct Pak {
    /// 0 not in the list, 1 saved, 2 "-id".
    listed: u8,
    installed: bool,
    removed: bool,
}

#[derive(Debug, Clone)]
struct Maker {
    /// 0 none of its packages, 1 the first, 2 all.
    installed: u8,
    removed: bool,
}

fn deb() -> impl Strategy<Value = Deb> {
    (
        0..4u8,
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(
            |(listed, installed, by_hand, ubuntus, removed, desktop)| Deb {
                listed,
                installed,
                // Installed by hand means installed.
                by_hand: by_hand && installed,
                ubuntus,
                removed,
                desktop,
            },
        )
}

fn pak() -> impl Strategy<Value = Pak> {
    (0..3u8, any::<bool>(), any::<bool>()).prop_map(|(listed, installed, removed)| Pak {
        listed,
        installed,
        removed,
    })
}

fn maker() -> impl Strategy<Value = Maker> {
    (0..3u8, any::<bool>()).prop_map(|(installed, removed)| Maker { installed, removed })
}

/// Every word an app on the made-up computer can have.
fn all_words() -> Vec<String> {
    UBUNTU_IDS
        .iter()
        .map(|i| format!("pkg:{i}"))
        .chain(FLATPAK_IDS.iter().map(|i| format!("flatpak:{i}")))
        .chain(MAKERS.iter().map(|m| (*m).to_owned()))
        .collect()
}

/// This computer's choices file: none, or skips (some on one line), and maybe only some.
fn choices() -> impl Strategy<Value = Option<String>> {
    let words = all_words();
    proptest::option::of(
        (
            proptest::sample::subsequence(words.clone(), 0..4),
            proptest::sample::subsequence(words, 0..3),
            any::<bool>(),
        )
            .prop_map(|(skip, only, one_line)| {
                let mut t = String::from("# chosen on the website\n");
                if one_line && !skip.is_empty() {
                    t += &format!("-{}\n", skip.join(" "));
                } else {
                    for s in &skip {
                        t += &format!("-{s}\n");
                    }
                }
                for o in &only {
                    t += &format!("{o}\n");
                }
                t
            }),
    )
}

fn facts() -> impl Strategy<Value = Facts> {
    (
        proptest::collection::vec(deb(), UBUNTU_IDS.len()),
        proptest::collection::vec(pak(), FLATPAK_IDS.len()),
        proptest::collection::vec(maker(), MAKERS.len()),
        choices(),
    )
        .prop_map(|(debs, paks, makers, choices)| {
            let mut f = Facts::default();
            f.lists.ubuntu = "# Apps from Ubuntu\n\n".into();
            let mut removed = String::new();
            for (id, d) in UBUNTU_IDS.iter().zip(&debs) {
                match d.listed {
                    1 => f.lists.ubuntu += &format!("{id}\n"),
                    2 => f.lists.ubuntu += &format!("{id:<30} # {id} (an app)\n"),
                    3 => f.lists.ubuntu += &format!("-{id}\n"),
                    _ => {}
                }
                if d.installed {
                    f.packages.insert((*id).into());
                }
                if d.by_hand {
                    f.by_hand.insert((*id).into());
                }
                if d.ubuntus {
                    f.ubuntus.insert((*id).into());
                }
                if d.removed {
                    removed = with_removed(&removed, &format!("pkg:{id}"));
                }
                if d.desktop {
                    f.desktop.insert(
                        (*id).into(),
                        (format!("The {id}"), Some(format!("{id}-icon"))),
                    );
                }
            }
            for (id, p) in FLATPAK_IDS.iter().zip(&paks) {
                match p.listed {
                    1 => f.lists.flatpaks += &format!("{id}\n"),
                    2 => f.lists.flatpaks += &format!("-{id}\n"),
                    _ => {}
                }
                if p.installed {
                    f.flatpaks.insert((*id).into(), format!("{id} app"));
                }
                if p.removed {
                    removed = with_removed(&removed, &format!("flatpak:{id}"));
                }
            }
            for (word, m) in MAKERS.iter().zip(&makers) {
                let parts = apps::APP_PARTS.iter().find(|(c, _)| c == word).unwrap().1;
                let n = match m.installed {
                    0 => 0,
                    1 => 1,
                    _ => parts.len(),
                };
                f.packages
                    .extend(parts[..n].iter().map(|p| (*p).to_owned()));
                if m.removed {
                    removed = with_removed(&removed, word);
                }
            }
            f.lists.removed = removed;
            f.lists.choices = choices;
            f
        })
}

/// Where each app should stand, worked out the long way.
fn expected(f: &Facts) -> BTreeMap<String, State> {
    let choices = f.lists.choices();
    let removed = words(&f.lists.removed);
    let mut out = BTreeMap::new();
    let mut put = |word: String, saved: bool, off: bool, installed: bool, shown: bool| {
        let s = if removed.contains(&word) {
            if installed {
                State::RemovedElsewhere
            } else {
                State::Removed
            }
        } else if saved && installed {
            State::Installed
        } else if saved && choices.chosen(&word) {
            State::Missing
        } else if saved {
            State::LeftOffHere
        } else if off {
            State::NotForNew
        } else if installed && shown {
            State::NotSaved
        } else {
            return;
        };
        out.insert(word, s);
    };
    for id in UBUNTU_IDS {
        let saved = lines(&f.lists.ubuntu).any(|l| l.id == id && !l.off);
        let off = lines(&f.lists.ubuntu).any(|l| l.id == id && l.off);
        let installed = f.packages.contains(id);
        // An installed package nobody listed shows only if you installed it yourself.
        put(
            format!("pkg:{id}"),
            saved,
            off,
            installed,
            f.by_hand.contains(id),
        );
    }
    for id in FLATPAK_IDS {
        let saved = lines(&f.lists.flatpaks).any(|l| l.id == id && !l.off);
        let off = lines(&f.lists.flatpaks).any(|l| l.id == id && l.off);
        put(
            format!("flatpak:{id}"),
            saved,
            off,
            f.flatpaks.contains_key(id),
            true,
        );
    }
    for (word, parts) in apps::APP_PARTS {
        let installed = parts.iter().any(|p| f.packages.contains(*p));
        put((*word).to_owned(), true, false, installed, true);
    }
    out
}

fn states(f: &Facts) -> BTreeMap<String, State> {
    list(f).into_iter().map(|a| (a.word, a.state)).collect()
}

/// The made-up computer after a button: its lists changed, the app installed or removed.
fn after(f: &Facts, app: &App, action: Action, everywhere: bool) -> Facts {
    let p = plan(app, action, everywhere);
    let mut g = f.clone();
    for c in &p.changes {
        g.lists = edited(&g.lists, app, *c);
    }
    if p.install {
        match app.source {
            Source::Flathub => {
                g.flatpaks.insert(app.id.clone(), app.name.clone());
            }
            Source::Maker => {
                g.packages.insert(app.packages[0].clone());
            }
            Source::Ubuntu | Source::Other => {
                g.packages.insert(app.id.clone());
                g.by_hand.insert(app.id.clone());
            }
        }
    }
    if p.uninstall {
        for pkg in &app.packages {
            g.packages.remove(pkg);
            g.by_hand.remove(pkg);
            g.flatpaks.remove(pkg);
        }
    }
    g
}

proptest! {
    #![proptest_config(crate::cases(256))]

    /// Every app shows once, where it stands as its lists, the choices and the computer
    /// say: removed on purpose before anything else, then saved, then kept off new
    /// computers, then installed and in no list.
    #[test]
    fn each_app_shows_once_where_it_stands(f in facts()) {
        let apps = list(&f);
        let words: BTreeSet<&str> = apps.iter().map(|a| a.word.as_str()).collect();
        prop_assert_eq!(words.len(), apps.len(), "{:?}", apps);
        let mut want = expected(&f);
        // The other makers' apps are always there too, as dot apps' own.
        for a in &apps {
            if a.source == Source::Maker && !MAKERS.contains(&a.word.as_str()) {
                want.entry(a.word.clone()).or_insert(a.state);
            }
        }
        prop_assert_eq!(states(&f), want);
        for a in &apps {
            if a.source != Source::Maker {
                prop_assert_eq!(a.word.clone(), format!("{}{}", a.source.prefix(), a.id));
            }
            prop_assert_eq!(a.installed, matches!(a.state, State::Installed | State::NotSaved | State::RemovedElsewhere) || (a.state == State::NotForNew && a.installed));
            // Removing takes what's there: never a package that isn't installed.
            if a.installed && a.source != Source::Flathub {
                prop_assert!(a.packages.iter().all(|p| f.packages.contains(p)), "{:?}", a);
            }
            // Only Ubuntu's own can be saved in a list from apt (a new computer has no other source).
            if a.state == State::NotSaved && a.source == Source::Ubuntu {
                prop_assert!(f.ubuntus.contains(&a.id), "{:?}", a);
            }
        }
    }

    /// Each button leaves its app where it says, and every other app where it was:
    /// Install → installed; Remove → left off this computer (if saved) or removed from every
    /// computer; Save → saved; Don't save → kept off new computers; and so on.
    #[test]
    fn every_button_does_what_it_says(f in facts()) {
        let before = states(&f);
        for app in list(&f) {
            let offered = actions(&app);
            // Nothing offered that can't be done.
            for a in &offered {
                match a {
                    Action::Install => prop_assert!(!app.installed, "{:?}", app),
                    Action::Remove => prop_assert!(app.installed, "{:?}", app),
                    Action::Save | Action::KeepOff => {
                        prop_assert!(app.source != Source::Maker, "{:?}", app);
                        if *a == Action::Save {
                            prop_assert!(app.source != Source::Other, "{:?}", app);
                        }
                    }
                    _ => {}
                }
            }
            for action in offered {
                for everywhere in [false, true] {
                    if action != Action::Remove && everywhere {
                        continue;
                    }
                    let g = after(&f, &app, action, everywhere);
                    let now = states(&g);
                    let chosen = g.lists.choices().chosen(&app.word);
                    let want = match (action, app.state) {
                        (Action::Install, State::NotForNew) => Some(State::NotForNew),
                        (Action::Install | Action::Keep, _) => Some(State::Installed),
                        (Action::Remove, State::RemovedElsewhere) => Some(State::Removed),
                        (Action::Remove, _) if everywhere => Some(State::Removed),
                        (Action::Remove, State::Installed) => Some(State::LeftOffHere),
                        (Action::Remove, State::NotForNew) => Some(State::NotForNew),
                        (Action::Remove, _) => None, // in no list, and gone
                        (Action::Save, _) if app.installed => Some(State::Installed),
                        (Action::Save, _) if chosen => Some(State::Missing),
                        (Action::Save, _) => Some(State::LeftOffHere),
                        (Action::KeepOff, _) => Some(State::NotForNew),
                        (Action::LeaveOffHere, _) => Some(State::LeftOffHere),
                        (Action::Forget, _) => Some(State::Removed),
                    };
                    prop_assert_eq!(now.get(&app.word).copied(), want, "{:?} {:?} on {:?}\n{:?}", action, everywhere, app, g.lists);
                    for (w, s) in &before {
                        if *w != app.word {
                            prop_assert_eq!(now.get(w), Some(s), "{:?} on {} moved {}\n{:?}", action, app.word, w, g.lists);
                        }
                    }
                    // A second press of the same changes nothing more (the lists are as they were).
                    if !matches!(action, Action::Install | Action::Remove) {
                        let p = plan(&app, action, everywhere);
                        let mut again = g.lists.clone();
                        for c in &p.changes {
                            again = edited(&again, &app, *c);
                        }
                        prop_assert_eq!(again, g.lists.clone(), "{:?} on {:?}", action, app);
                    }
                }
            }
        }
    }
}

/// A list as people write them: comments, blank lines, entries with and without comments,
/// "-name" lines, and an ID that's on more than one line.
fn list_text() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            Just("# a comment\n".to_owned()),
            Just("\n".to_owned()),
            "[a-z][a-z0-9.-]{0,8}".prop_map(|id| format!("{id}\n")),
            ("[a-z][a-z0-9.-]{0,8}", "[A-Za-z ()]{0,12}")
                .prop_map(|(id, c)| format!("{id:<30} # {c}\n")),
            "[a-z][a-z0-9.-]{0,8}".prop_map(|id| format!("-{id}\n")),
            Just("vlc\n".to_owned()),
            Just("-vlc   # not here\n".to_owned()),
        ],
        0..10,
    )
    .prop_map(|v| v.concat())
}

/// The lines that aren't this ID's, as they were.
fn others(text: &str, id: &str) -> Vec<String> {
    text.lines()
        .filter(|l| entry_of(l).is_none_or(|e| e.id != id))
        .map(str::to_owned)
        .collect()
}

proptest! {
    #![proptest_config(crate::cases(256))]

    /// Saving, keeping off and removing an ID change only its own lines, and leave it saved,
    /// kept off, or gone, as list_of (what dot install and dot apps read) sees it.
    #[test]
    fn list_edits_touch_only_their_own_line(
        text in list_text(),
        id in prop_oneof![Just("vlc".to_owned()), "[a-z][a-z0-9.-]{0,8}"],
        comment in "[A-Za-z ]{0,10}",
        sorted in any::<bool>(),
    ) {
        let s = saved(&text, &id, &comment, sorted);
        prop_assert!(crate::choices::list_of(&s).contains(&id));
        prop_assert!(!lines(&s).any(|l| l.id == id && l.off));
        prop_assert_eq!(others(&s, &id), others(&text, &id));
        if lines(&text).any(|l| l.id == id && !l.off) && !lines(&text).any(|l| l.id == id && l.off) {
            prop_assert_eq!(&s, &text, "already saved: left as it was");
        }

        let k = kept_off(&text, &id, &comment);
        prop_assert!(!crate::choices::list_of(&k).contains(&id));
        prop_assert_eq!(lines(&k).filter(|l| l.id == id).count(), 1);
        prop_assert!(lines(&k).any(|l| l.id == id && l.off));
        prop_assert_eq!(others(&k, &id), others(&text, &id));

        let w = without_id(&text, &id);
        prop_assert!(!lines(&w).any(|l| l.id == id));
        prop_assert_eq!(others(&w, &id), others(&text, &id));

        let r = with_removed(&text, &id);
        prop_assert!(words(&r).contains(&id));
        prop_assert_eq!(with_removed(&r, &id), r.clone());
    }

    /// The choices file: left off here, it isn't chosen; chosen here, it is; nothing else
    /// changes either way.
    #[test]
    fn choices_edits_change_only_their_word(
        text in choices(),
        word in proptest::sample::select(all_words()),
    ) {
        let chosen = |t: &Option<String>, w: &str| Choices::from("", "", t.clone()).chosen(w);
        let off = left_off_here(text.as_deref(), &word);
        let on = chosen_here(text.as_deref(), &word);
        let not_off = not_left_off(text.as_deref(), &word);
        prop_assert!(!chosen(&off, &word));
        prop_assert!(chosen(&on, &word));
        prop_assert!(!Choices::from("", "", not_off.clone()).skip.contains(&word));
        for w in all_words().iter().filter(|w| **w != word) {
            prop_assert_eq!(chosen(&off, w), chosen(&text, w), "{}", w);
            prop_assert_eq!(chosen(&on, w), chosen(&text, w), "{}", w);
            prop_assert_eq!(chosen(&not_off, w), chosen(&text, w), "{}", w);
        }
        // And back: left off, then chosen, it's chosen.
        prop_assert!(chosen(&chosen_here(off.as_deref(), &word), &word));
    }
}

proptest! {
    #![proptest_config(crate::cases(256))]

    /// dot push's flatpaks.txt: the apps installed here and the saved ones this computer
    /// doesn't take, the "-id" lines kept, and never an app removed on purpose or kept off
    /// new computers as a saved one; written again from itself, the same.
    #[test]
    fn dot_push_never_saves_a_removed_flatpak(
        installed in proptest::sample::subsequence(FLATPAK_IDS.to_vec(), 0..=3),
        listed in proptest::collection::vec(0..3u8, FLATPAK_IDS.len()),
        removed in proptest::sample::subsequence(FLATPAK_IDS.to_vec(), 0..=3),
        text in choices(),
    ) {
        let saved: String = FLATPAK_IDS.iter().zip(&listed).map(|(id, l)| match l {
            1 => format!("{id}\n"),
            2 => format!("-{id}\n"),
            _ => String::new(),
        }).collect();
        let removed: BTreeSet<String> = removed.iter().map(|r| format!("flatpak:{r}")).collect();
        let choices = Choices::from("", "", text);
        let installed = installed.join("\n");
        let out = crate::snapshot::flatpak_lines(&installed, &saved, &choices, &removed);
        let got: BTreeSet<String> = out.lines().map(str::to_owned).collect();
        for (id, l) in FLATPAK_IDS.iter().zip(&listed) {
            let gone = removed.contains(&format!("flatpak:{id}"));
            let here = installed.lines().any(|i| i == *id);
            let kept_off = *l == 2;
            let want_saved = !gone && !kept_off
                && (here || (*l == 1 && !choices.chosen(&format!("flatpak:{id}"))));
            prop_assert_eq!(got.contains(*id), want_saved, "{} in {:?}", id, got);
            prop_assert_eq!(got.contains(&format!("-{id}")), kept_off && !gone, "{} in {:?}", id, got);
        }
        let mut sorted: Vec<&str> = got.iter().map(String::as_str).collect();
        sorted.sort();
        let again = crate::snapshot::flatpak_lines(&installed, &(sorted.join("\n") + "\n"), &choices, &removed);
        prop_assert_eq!(again.lines().map(str::to_owned).collect::<BTreeSet<_>>(), got);
    }
}

#[test]
fn desktop_entries() {
    let vlc = "[Desktop Entry]\nVersion=1.0\nName=VLC media player\nName[fr]=Lecteur\nIcon=vlc\nType=Application\n\n[Desktop Action play]\nName=Play\n";
    assert_eq!(
        desktop_entry(vlc),
        Some(("VLC media player".into(), Some("vlc".into())))
    );
    assert_eq!(
        desktop_entry("[Desktop Entry]\nName=Hidden one\nNoDisplay=true\n"),
        None
    );
    assert_eq!(
        desktop_entry("[Desktop Entry]\nName=A link\nType=Link\n"),
        None
    );
    assert_eq!(
        desktop_entry("[Desktop Action x]\nName=Not the entry\n"),
        None
    );
    assert_eq!(
        desktop_entry("[Desktop Entry]\nName=No icon\n"),
        Some(("No icon".into(), None))
    );
}

#[test]
fn what_apt_would_remove() {
    let sim = "NOTE: This is only a simulation!\nReading package lists...\nRemv ubuntu-desktop [1.539]\nRemv deja-dup [46.1-1]\nRemv libfoo1:amd64 [2.0]\n";
    assert_eq!(
        removals(sim),
        ["ubuntu-desktop", "deja-dup", "libfoo1:amd64"]
    );
}

#[test]
fn a_saved_ubuntu_app_keeps_its_name_as_a_comment() {
    let app = App {
        word: "pkg:vlc".into(),
        id: "vlc".into(),
        name: "VLC media player".into(),
        about: String::new(),
        source: Source::Ubuntu,
        state: State::NotSaved,
        installed: true,
        packages: vec!["vlc".into()],
        icon: None,
    };
    let lists = Lists {
        ubuntu: "deja-dup                       # Backups\n".into(),
        ..Lists::default()
    };
    assert_eq!(
        edited(&lists, &app, Change::Save).ubuntu,
        "deja-dup                       # Backups\nvlc                            # VLC media player\n"
    );
    assert_eq!(
        edited(&lists, &app, Change::KeepOff).ubuntu,
        "deja-dup                       # Backups\n-vlc                           # VLC media player\n"
    );
    let removed = edited(&lists, &app, Change::Forget).removed;
    assert!(removed.starts_with("# Apps removed on purpose"));
    assert!(removed.ends_with("\npkg:vlc\n"));
}
