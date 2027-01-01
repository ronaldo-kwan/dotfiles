use super::*;
use proptest::prelude::*;
use std::collections::BTreeMap;

const UBUNTU_IDS: [&str; 5] = ["vlc", "gimp", "gnome-tweaks", "mytool", "docker.io"];
const FLATPAK_IDS: [&str; 3] = [
    "org.gnome.Boxes",
    "com.discordapp.Discord",
    "md.obsidian.Obsidian",
];
const MAKERS: [&str; 3] = ["app:chrome", "app:steam", "app:protonvpn"];
const SNAP_IDS: [&str; 2] = ["docker", "spotify"];

/// One Ubuntu package on the made-up computer.
#[derive(Debug, Clone)]
struct Deb {
    /// 0 not in the list, 1 saved, 2 saved with a comment, 3 "-name".
    listed: u8,
    installed: bool,
    by_hand: bool,
    ubuntus: bool,
    desktop: bool,
    /// Ubuntu's desktop needs it (only when installed).
    needed: bool,
}

#[derive(Debug, Clone)]
struct Pak {
    /// 0 not in the list, 1 saved, 2 "-id".
    listed: u8,
    installed: bool,
    /// Installed from somewhere other than Flathub (only when installed).
    elsewhere: bool,
}

#[derive(Debug, Clone)]
struct Maker {
    /// 0 none of its packages, 1 the first, 2 all.
    installed: u8,
}

fn deb() -> impl Strategy<Value = Deb> {
    (
        0..4u8,
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        proptest::bool::weighted(0.2),
    )
        .prop_map(
            |(listed, installed, by_hand, ubuntus, desktop, needed)| Deb {
                listed,
                installed,
                // Installed by hand means installed.
                by_hand: by_hand && installed,
                ubuntus,
                desktop,
                needed: needed && installed,
            },
        )
}

fn pak() -> impl Strategy<Value = Pak> {
    (0..3u8, any::<bool>(), proptest::bool::weighted(0.2)).prop_map(
        |(listed, installed, elsewhere)| Pak {
            listed,
            installed,
            elsewhere: elsewhere && installed,
        },
    )
}

fn maker() -> impl Strategy<Value = Maker> {
    (0..3u8).prop_map(|installed| Maker { installed })
}

/// Every word an app on the made-up computer can have.
fn all_words() -> Vec<String> {
    UBUNTU_IDS
        .iter()
        .map(|i| format!("pkg:{i}"))
        .chain(FLATPAK_IDS.iter().map(|i| format!("flatpak:{i}")))
        .chain(MAKERS.iter().map(|m| (*m).to_owned()))
        .chain(["app:storyteller".to_owned(), TOOLKIT.to_owned()])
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
        proptest::collection::vec(any::<bool>(), SNAP_IDS.len()),
        // An NVIDIA card, Storyteller's container, the NVIDIA Container Toolkit.
        (any::<bool>(), any::<bool>(), any::<bool>()),
    )
        .prop_map(
            |(debs, paks, makers, choices, snaps, (nvidia, storyteller, toolkit))| {
                let mut f = Facts {
                    nvidia,
                    ..Facts::default()
                };
                if storyteller {
                    f.containers.insert("storyteller".into());
                }
                if toolkit {
                    f.packages.insert(TOOLKIT_PACKAGE.into());
                }
                f.lists.ubuntu = "# Apps from Ubuntu\n\n".into();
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
                    if d.needed {
                        f.desktop_needs.insert((*id).into());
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
                    if p.elsewhere {
                        f.flatpaks_elsewhere.insert((*id).into());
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
                }
                for (id, here) in SNAP_IDS.iter().zip(&snaps) {
                    if *here {
                        f.snaps.insert((*id).into(), (format!("The {id}"), None));
                    }
                }
                f.lists.choices = choices;
                f
            },
        )
}

/// Where each app should stand, worked out the long way.
fn expected(f: &Facts) -> BTreeMap<String, State> {
    let choices = f.lists.choices();
    let mut out = BTreeMap::new();
    let mut put = |word: String, saved: bool, installed: bool, shown: bool| {
        let s = if saved && installed {
            State::Installed
        } else if saved && choices.chosen(&word) {
            State::Missing
        } else if saved {
            State::UninstalledHere
        } else if installed && shown {
            State::OnlyHere
        } else {
            return;
        };
        out.insert(word, s);
    };
    for id in UBUNTU_IDS {
        let saved = lines(&f.lists.ubuntu).any(|l| l.id == id && !l.off);
        let off = lines(&f.lists.ubuntu).any(|l| l.id == id && l.off);
        let installed = f.packages.contains(id);
        // An installed package that isn't saved shows if you installed it yourself, or its
        // list names it as "-name".
        put(
            format!("pkg:{id}"),
            saved,
            installed,
            f.by_hand.contains(id) || off,
        );
    }
    for id in FLATPAK_IDS {
        let saved = lines(&f.lists.flatpaks).any(|l| l.id == id && !l.off);
        put(
            format!("flatpak:{id}"),
            saved,
            f.flatpaks.contains_key(id),
            true,
        );
    }
    for (word, parts) in apps::APP_PARTS {
        let installed = parts.iter().any(|p| f.packages.contains(*p));
        put((*word).to_owned(), true, installed, true);
    }
    // A snap shows while it's here, never saved.
    for id in SNAP_IDS {
        put(format!("snap:{id}"), false, f.snaps.contains_key(id), true);
    }
    // Storyteller: dot apps' own, on an NVIDIA computer or while its container is here.
    let here = f.containers.contains("storyteller");
    if f.nvidia || here {
        put("app:storyteller".into(), true, here, true);
    }
    // Docker's NVIDIA support: while it's here, or on an NVIDIA computer with Docker.
    let toolkit = f.packages.contains(TOOLKIT_PACKAGE);
    let docker = f.packages.contains("docker.io")
        || lines(&f.lists.ubuntu).any(|l| l.id == "docker.io" && !l.off);
    if toolkit || (f.nvidia && docker) {
        put(TOOLKIT.into(), true, toolkit, true);
    }
    out
}

fn states(f: &Facts) -> BTreeMap<String, State> {
    list(f).into_iter().map(|a| (a.word, a.state)).collect()
}

/// The made-up computer after a button: its lists changed, the app installed or removed.
fn after(f: &Facts, app: &App, action: Action) -> Facts {
    let p = plan(app, action);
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
            Source::Docker => {
                g.containers.insert(app.id.clone());
            }
            Source::Ubuntu | Source::Other => {
                g.packages.insert(app.id.clone());
                g.by_hand.insert(app.id.clone());
            }
            Source::Snap => {
                g.snaps.insert(app.id.clone(), (app.name.clone(), None));
            }
        }
    }
    if p.uninstall {
        if app.source == Source::Docker {
            g.containers.remove(&app.id);
        }
        for pkg in &app.packages {
            g.packages.remove(pkg);
            g.by_hand.remove(pkg);
            g.flatpaks.remove(pkg);
            g.snaps.remove(pkg);
        }
    }
    g
}

proptest! {
    #![proptest_config(crate::cases(256))]

    /// Every app shows once, where it stands as its lists, the choices and the computer
    /// say: saved (installed, not yet, or uninstalled here), or only on this computer.
    #[test]
    fn each_app_shows_once_where_it_stands(f in facts()) {
        let apps = list(&f);
        let words: BTreeSet<&str> = apps.iter().map(|a| a.word.as_str()).collect();
        prop_assert_eq!(words.len(), apps.len(), "{:?}", apps);
        let mut want = expected(&f);
        // The other makers' apps are always there too, as dot apps' own.
        for a in &apps {
            let other_maker = apps::APP_PARTS.iter().any(|(w, _)| *w == a.word);
            if other_maker && !MAKERS.contains(&a.word.as_str()) {
                want.entry(a.word.clone()).or_insert(a.state);
            }
        }
        prop_assert_eq!(states(&f), want);
        for a in &apps {
            if a.source != Source::Maker {
                prop_assert_eq!(a.word.clone(), format!("{}{}", a.source.prefix(), a.id));
            }
            prop_assert_eq!(a.installed, matches!(a.state, State::Installed | State::OnlyHere));
            // Ubuntu's desktop needs it when it needs one of its installed packages.
            let needs = a.installed && matches!(a.source, Source::Maker | Source::Ubuntu | Source::Other)
                && a.packages.iter().any(|p| f.desktop_needs.contains(p));
            prop_assert_eq!(a.desktop_needs, needs, "{:?}", a);
            // Uninstalling takes what's there: never a package that isn't installed.
            match a.source {
                Source::Flathub => {}
                Source::Snap => prop_assert!(a.packages.iter().all(|p| f.snaps.contains_key(p)), "{:?}", a),
                _ if a.installed => prop_assert!(a.packages.iter().all(|p| f.packages.contains(p)), "{:?}", a),
                _ => {}
            }
            // Only on this computer and Ubuntu's: Ubuntu's archive has it. A "-name" line
            // in its list doesn't make it Ubuntu's: a downloaded .deb can have one.
            if a.state == State::OnlyHere && a.source == Source::Ubuntu {
                prop_assert!(f.ubuntus.contains(&a.id), "{:?}", a);
            }
            // Save puts only what a new computer can get from its list: from Ubuntu's
            // archive or from Flathub, never a .deb, a PPA's, a snap or another remote's.
            if can_save(a) {
                match a.source {
                    Source::Ubuntu => prop_assert!(f.ubuntus.contains(&a.id), "{:?}", a),
                    Source::Flathub => prop_assert!(!f.flatpaks_elsewhere.contains(&a.id), "{:?}", a),
                    _ => prop_assert!(false, "{:?} can't be saved", a),
                }
            }
        }
    }

    /// Each app has one button, Install when it isn't here and Uninstall when it is (none
    /// for one Ubuntu's desktop needs), and it leaves the app where it says and every other
    /// app where it was. Only this computer
    /// changes: the saved lists never do, so a saved app uninstalled here stays saved.
    #[test]
    fn every_button_does_what_it_says(f in facts()) {
        let before = states(&f);
        for app in list(&f) {
            let offered = actions(&app);
            let want_offered = if !app.installed {
                vec![Action::Install]
            } else if app.desktop_needs || app.word == TOOLKIT {
                // The toolkit's choice also sets up the NVIDIA driver: never left off here.
                vec![]
            } else {
                vec![Action::Uninstall]
            };
            prop_assert_eq!(offered.clone(), want_offered, "{:?}", app);
            for action in offered {
                let g = after(&f, &app, action);
                let now = states(&g);
                let want = match (action, app.state) {
                    (Action::Install, _) => Some(State::Installed),
                    // Storyteller can't run without an NVIDIA card: once it's gone, there's
                    // nothing to offer there.
                    (Action::Uninstall, _) if app.source == Source::Docker && !f.nvidia => None,
                    (Action::Uninstall, State::Installed) => Some(State::UninstalledHere),
                    (Action::Uninstall, _) => None, // only here, and gone
                };
                prop_assert_eq!(now.get(&app.word).copied(), want, "{:?} on {:?}\n{:?}", action, app, g.lists);
                for (w, s) in &before {
                    // Docker's NVIDIA support is offered only with Docker.
                    let follows = *w == TOOLKIT && app.word == "pkg:docker.io";
                    if *w != app.word && !follows {
                        prop_assert_eq!(now.get(w), Some(s), "{:?} on {} moved {}\n{:?}", action, app.word, w, g.lists);
                    }
                }
                prop_assert_eq!(&g.lists.ubuntu, &f.lists.ubuntu);
                prop_assert_eq!(&g.lists.flatpaks, &f.lists.flatpaks);
                // A second press of the same changes nothing more.
                let mut again = g.lists.clone();
                for c in &plan(&app, action).changes {
                    again = edited(&again, &app, *c);
                }
                prop_assert_eq!(again, g.lists.clone(), "{:?} on {:?}", action, app);
            }
        }
    }
}

proptest! {
    #![proptest_config(crate::cases(256))]

    /// The choices file: uninstalled here, it isn't chosen. Installed here, it is, and nothing
    /// else changes either way.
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

    /// dot push's flatpaks.txt: the apps installed here and every saved one, installed or
    /// not, the "-id" lines kept, and never an app kept off new computers as a saved one, and
    /// written again from itself, the same.
    #[test]
    fn dot_push_keeps_saved_flatpaks_and_kept_off_ones(
        installed in proptest::sample::subsequence(FLATPAK_IDS.to_vec(), 0..=3),
        listed in proptest::collection::vec(0..3u8, FLATPAK_IDS.len()),
    ) {
        let saved: String = FLATPAK_IDS.iter().zip(&listed).map(|(id, l)| match l {
            1 => format!("{id}\n"),
            2 => format!("-{id}\n"),
            _ => String::new(),
        }).collect();
        let installed = installed.join("\n");
        let out = crate::snapshot::flatpak_lines(&installed, &saved);
        let got: BTreeSet<String> = out.lines().map(str::to_owned).collect();
        for (id, l) in FLATPAK_IDS.iter().zip(&listed) {
            let here = installed.lines().any(|i| i == *id);
            let kept_off = *l == 2;
            let want_saved = !kept_off && (here || *l == 1);
            prop_assert_eq!(got.contains(*id), want_saved, "{} in {:?}", id, got);
            prop_assert_eq!(got.contains(&format!("-{id}")), kept_off, "{} in {:?}", id, got);
        }
        let mut sorted: Vec<&str> = got.iter().map(String::as_str).collect();
        sorted.sort();
        let again = crate::snapshot::flatpak_lines(&installed, &(sorted.join("\n") + "\n"));
        prop_assert_eq!(again.lines().map(str::to_owned).collect::<BTreeSet<_>>(), got);
    }
}

/// dot push writes flatpaks.txt again from what's installed: every app keeps its comment,
/// installed or not, kept off new computers or not, and a second push changes nothing.
#[test]
fn dot_push_keeps_the_flatpaks_comments() {
    let saved = "com.bilingify.readest          # Readest, e-book reader\n\
                 org.gnome.Boxes\n\
                 md.obsidian.Obsidian           # Obsidian, notes\n\
                 -org.gnome.Maps                # Maps, finds places\n";
    let installed = "com.bilingify.readest\norg.gnome.Boxes\norg.gnome.Calendar\n";
    // Obsidian is saved but not installed here (yet, say): it stays, for every computer.
    let out = crate::snapshot::flatpak_lines(installed, saved);
    let mut got: Vec<&str> = out.lines().collect();
    got.sort();
    got.dedup();
    assert_eq!(
        got,
        [
            "-org.gnome.Maps                # Maps, finds places",
            "com.bilingify.readest          # Readest, e-book reader",
            "md.obsidian.Obsidian           # Obsidian, notes",
            "org.gnome.Boxes",
            "org.gnome.Calendar",
        ]
    );
    let again = crate::snapshot::flatpak_lines(installed, &(got.join("\n") + "\n"));
    let mut again: Vec<&str> = again.lines().collect();
    again.sort();
    again.dedup();
    assert_eq!(again, got);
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

/// The kind of app under its name: the launcher's GenericName, in sentence case, and nothing
/// for a sentence, the app's own name again, or another section's.
#[test]
fn what_kind_of_app() {
    let kind = |generic: &str| desktop_kind(&format!("[Desktop Entry]\nName=Thing\n{generic}"));
    assert_eq!(
        kind("GenericName=Media Player\n"),
        Some("Media player".into())
    );
    assert_eq!(
        kind("GenericName=AI Assistant\n"),
        Some("AI assistant".into())
    );
    assert_eq!(
        kind("GenericName=BitTorrent client\n"),
        Some("BitTorrent client".into())
    );
    assert_eq!(
        kind("GenericName=Streaming/Recording Software\n"),
        Some("Streaming/recording software".into())
    );
    assert_eq!(
        kind("GenericName[de]=Medienwiedergabe\nGenericName=Web Browser\n"),
        Some("Web browser".into())
    );
    assert_eq!(
        kind("GenericName=An open source cross-platform alternative to AirDrop\n"),
        None
    );
    assert_eq!(kind("GenericName=thing\n"), None);
    assert_eq!(kind("GenericName=\n"), None);
    assert_eq!(kind("Comment=Play videos\n"), None);
    assert_eq!(
        desktop_kind("[Desktop Action x]\nGenericName=Not the entry\n"),
        None
    );
}

/// A maker's app takes the kind its package's launcher says. An app without one has none.
#[test]
fn apps_say_their_kind() {
    let mut f = Facts::default();
    f.lists.ubuntu = "vlc\nrclone\n".into();
    for p in ["vlc", "rclone", "code"] {
        f.packages.insert(p.into());
    }
    f.kinds.insert("pkg:vlc".into(), "Media player".into());
    f.kinds.insert("pkg:code".into(), "Text editor".into());
    let kind = |word: &str| {
        list(&f)
            .into_iter()
            .find(|a| a.word == word)
            .map(|a| a.kind)
    };
    assert_eq!(kind("pkg:vlc").as_deref(), Some("Media player"));
    assert_eq!(kind("pkg:rclone").as_deref(), Some(""));
    assert_eq!(kind("app:code").as_deref(), Some("Text editor"));
}

#[test]
fn an_app_whose_launcher_doesnt_say_gets_its_kind_from_the_list_or_dot_apps() {
    let mut f = Facts::default();
    f.lists.ubuntu = "deja-dup  # Backups, backs up your files\ngnome-tweaks  # Tweaks\n".into();
    f.lists.flatpaks = "md.obsidian.Obsidian  # Obsidian, notes (Markdown)\n".into();
    for p in ["deja-dup", "gnome-tweaks", "steam-launcher"] {
        f.packages.insert(p.into());
    }
    f.desktop
        .insert("deja-dup".into(), ("Backups".into(), None));
    f.desktop
        .insert("gnome-tweaks".into(), ("Tweaks".into(), None));
    f.flatpaks
        .insert("md.obsidian.Obsidian".into(), "Obsidian".into());
    let kind = |f: &Facts, word: &str| list(f).into_iter().find(|a| a.word == word).map(|a| a.kind);
    assert_eq!(
        kind(&f, "pkg:deja-dup").as_deref(),
        Some("Backs up your files")
    );
    assert_eq!(kind(&f, "pkg:gnome-tweaks").as_deref(), Some(""));
    assert_eq!(
        kind(&f, "flatpak:md.obsidian.Obsidian").as_deref(),
        Some("Notes")
    );
    assert_eq!(kind(&f, "app:steam").as_deref(), Some("Game store"));
    // A launcher's own kind wins.
    f.kinds.insert("pkg:deja-dup".into(), "Backup tool".into());
    assert_eq!(kind(&f, "pkg:deja-dup").as_deref(), Some("Backup tool"));
}

#[test]
fn a_comments_kind() {
    assert_eq!(
        comment_kind("Backups, backs up your files"),
        "Backs up your files"
    );
    assert_eq!(
        comment_kind("Software, GNOME's app store"),
        "GNOME's app store"
    );
    assert_eq!(comment_kind("Obsidian, notes (Markdown)"), "Notes");
    assert_eq!(comment_kind("Tweaks"), "");
    assert_eq!(comment_kind(""), "");
}

/// What you downloaded yourself can't be saved: a .deb with a "-name" line in the Ubuntu
/// list, one with none, and a Flatpak from another remote. Ubuntu's own and Flathub's can.
#[test]
fn apps_from_elsewhere_cant_be_saved() {
    let mut f = Facts::default();
    f.lists.ubuntu = "-localsend                     # LocalSend, sends files\n-gimp\n".into();
    for p in ["localsend", "gimp", "mytool"] {
        f.packages.insert(p.into());
        f.by_hand.insert(p.into());
    }
    f.ubuntus.insert("gimp".into());
    f.flatpaks.insert("org.gnome.Maps".into(), "Maps".into());
    f.flatpaks.insert("com.example.Tool".into(), "Tool".into());
    f.flatpaks_elsewhere.insert("com.example.Tool".into());
    let apps = list(&f);
    let app = |w: &str| {
        apps.iter()
            .find(|a| a.word == w)
            .unwrap_or_else(|| panic!("{w}"))
    };
    assert_eq!(app("pkg:localsend").source, Source::Other);
    assert!(!can_save(app("pkg:localsend")));
    assert!(!can_save(app("pkg:mytool")));
    assert!(!can_save(app("flatpak:com.example.Tool")));
    assert_eq!(app("pkg:gimp").source, Source::Ubuntu);
    assert!(can_save(app("pkg:gimp")));
    assert!(can_save(app("flatpak:org.gnome.Maps")));
}

#[test]
fn flatpaks_from_another_remote() {
    let (apps, elsewhere) = crate::applist::flatpak_list(
        "org.gnome.Maps\tMaps\tflathub\ncom.example.Tool\tTool\texample-repo\n\n",
    );
    assert_eq!(apps.len(), 2);
    assert_eq!(apps["org.gnome.Maps"], "Maps");
    assert_eq!(
        elsewhere.into_iter().collect::<Vec<_>>(),
        ["com.example.Tool"]
    );
}

fn only_here(word: &str, id: &str, source: Source) -> App {
    App {
        word: word.into(),
        id: id.into(),
        name: "LocalSend".into(),
        about: String::new(),
        kind: String::new(),
        source,
        state: State::OnlyHere,
        installed: true,
        packages: vec![id.into()],
        icon: None,
        desktop_needs: false,
        category: Category::System,
        elsewhere: false,
    }
}

#[test]
fn saved_apps_that_go_along_are_left_off_too() {
    let saved = |word: &str, id: &str, source| App {
        state: State::Installed,
        ..only_here(word, id, source)
    };
    let apps = [
        saved("pkg:gnome-software", "gnome-software", Source::Ubuntu),
        saved("pkg:the-plugin", "the-plugin", Source::Ubuntu),
        saved("pkg:vlc", "vlc", Source::Ubuntu),
        saved(TOOLKIT, "nvidia-container-toolkit", Source::Maker),
        only_here("pkg:mine", "mine", Source::Ubuntu),
    ];
    let goes = [
        "gnome-software",
        "the-plugin:amd64",
        "nvidia-container-toolkit",
        "mine",
    ]
    .map(str::to_owned);
    let words: Vec<&str> = goes_along(&apps, &apps[0], &goes)
        .iter()
        .map(|a| a.word.as_str())
        .collect();
    assert_eq!(words, ["pkg:the-plugin"]);
}

#[test]
fn save_adds_an_app_thats_only_here_to_its_list() {
    let lists = Lists {
        ubuntu: "vlc                            # VLC media player\n-localsend                     # LocalSend, sends files\n".into(),
        flatpaks: "org.gnome.Boxes\n".into(),
        ..Lists::default()
    };
    // Kept off new computers: its "-" goes, its comment stays.
    let app = only_here("pkg:localsend", "localsend", Source::Ubuntu);
    let after = saved(&lists, &app).unwrap();
    assert_eq!(
        after.ubuntu,
        "vlc                            # VLC media player\nlocalsend                      # LocalSend, sends files\n"
    );
    assert_eq!(after.flatpaks, lists.flatpaks);
    // Not in its list: a line at the end, with its name.
    let app = only_here("pkg:gimp", "gimp", Source::Ubuntu);
    let after = saved(&lists, &app).unwrap();
    assert!(
        after
            .ubuntu
            .ends_with("\ngimp                           # LocalSend\n")
    );
    assert!(lines(&after.ubuntu).any(|l| l.id == "gimp" && !l.off));
    // A Flatpak goes in flatpaks.txt.
    let app = only_here("flatpak:org.gnome.Maps", "org.gnome.Maps", Source::Flathub);
    let after = saved(&lists, &app).unwrap();
    assert!(lines(&after.flatpaks).any(|l| l.id == "org.gnome.Maps" && !l.off));
    assert_eq!(after.ubuntu, lists.ubuntu);
    // Snaps, a package from a source you added, and saved apps can't be saved here.
    assert!(saved(&lists, &only_here("snap:spotify", "spotify", Source::Snap)).is_none());
    assert!(saved(&lists, &only_here("pkg:mytool", "mytool", Source::Other)).is_none());
    let mut saved_app = only_here("pkg:vlc", "vlc", Source::Ubuntu);
    saved_app.state = State::Installed;
    assert!(!can_save(&saved_app));
    assert!(saved(&lists, &saved_app).is_none());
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
fn uninstalling_a_saved_app_here_keeps_it_saved() {
    let app = App {
        word: "pkg:vlc".into(),
        id: "vlc".into(),
        name: "VLC media player".into(),
        about: String::new(),
        kind: String::new(),
        source: Source::Ubuntu,
        state: State::Installed,
        installed: true,
        packages: vec!["vlc".into()],
        icon: None,
        desktop_needs: false,
        category: Category::Media,
        elsewhere: false,
    };
    let lists = Lists {
        ubuntu: "vlc                            # VLC media player\n".into(),
        ..Lists::default()
    };
    let p = plan(&app, Action::Uninstall);
    assert!(p.uninstall && !p.install);
    let mut after = lists.clone();
    for c in &p.changes {
        after = edited(&after, &app, *c);
    }
    assert_eq!(after.ubuntu, lists.ubuntu);
    assert_eq!(after.choices.as_deref(), Some("-pkg:vlc\n"));
}

/// apt-cache's tree: a package needs what it depends on with no other installed choice,
/// all the way down. "a | b" needs neither, and a virtual package with one provider needs it.
#[test]
fn what_ubuntus_desktop_needs() {
    let tree = "\
ubuntu-desktop-minimal
  Depends: gnome-shell
  Depends: libcanberra0:amd64
 |Depends: pipewire-pulse
  Depends: pulseaudio
  Depends: <default-dbus-session-bus>
    dbus-user-session
  PreDepends: base-files
gnome-shell
  Depends: gnome-backgrounds
 |Depends: fonts-cantarell
  Depends: fonts-roboto
libcanberra0
  Depends: sound-theme-freedesktop
sound-theme-freedesktop
pipewire-pulse
pulseaudio
dbus-user-session
base-files
gnome-backgrounds
fonts-cantarell
fonts-roboto
vlc
  Depends: libvlc5
libvlc5
";
    let needed = needed_by(tree, &["ubuntu-desktop-minimal", "gdm3"]);
    let want: BTreeSet<String> = [
        "ubuntu-desktop-minimal",
        "gnome-shell",
        "libcanberra0",
        "sound-theme-freedesktop",
        "dbus-user-session",
        "base-files",
        "gnome-backgrounds",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    assert_eq!(needed, want);
    assert!(needed_by("", &["gnome-shell"]).is_empty());
}

#[test]
fn which_removals_take_the_desktop() {
    let goes: Vec<String> = [
        "sound-theme-freedesktop",
        "gdm3",
        "gnome-shell:amd64",
        "libcanberra0",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    assert_eq!(takes_desktop(&goes), ["gdm3", "gnome-shell"]);
    assert!(takes_desktop(&["vlc".to_owned()]).is_empty());
}

/// Against this computer's own apt, when asked: GNOME's sounds are the desktop's, VLC isn't.
#[test]
#[ignore]
fn this_computers_desktop() {
    let f = read(&crate::paths::Paths::discover().unwrap());
    eprintln!("{} packages", f.desktop_needs.len());
    eprintln!("your snaps: {:?}", f.snaps.keys().collect::<Vec<_>>());
    for a in list(&f) {
        eprintln!(
            "app: {:?} {:?} {} ({})",
            a.category.shelf(),
            a.category,
            a.name,
            a.word
        );
    }
    for a in list(&f).iter().filter(|a| a.desktop_needs) {
        eprintln!("needed: {} ({})", a.name, a.packages.join(" "));
    }
    assert!(f.desktop_needs.contains("sound-theme-freedesktop") || f.desktop_needs.is_empty());
    assert!(!f.desktop_needs.contains("vlc"));
    let c = containers();
    for p in ["docker.io", "nvidia-container-toolkit", "docker-compose-v2"] {
        if let Ok(goes) = removal_preview(&[p.to_owned()]) {
            eprintln!("{p}: {:?}", removal_warnings(&goes, &c));
        }
    }
}

/// Docker's containers: running or not, and on the GPU through the nvidia runtime or a GPU
/// request.
#[test]
fn storyteller_and_what_it_runs_on_are_one_group_on_the_apps_page() {
    let mut f = Facts {
        nvidia: true,
        ..Facts::default()
    };
    f.lists.ubuntu =
        "docker.io  # Docker, for containers (Storyteller)\ndocker-compose-v2\nvlc\n".into();
    f.packages
        .extend(["docker.io", "docker-compose-v2", "vlc", TOOLKIT_PACKAGE].map(String::from));
    f.containers.insert("storyteller".into());
    f.commands
        .extend(["docker.io", "docker-compose-v2"].map(String::from));
    let apps = list(&f);
    let group: BTreeSet<&str> = apps
        .iter()
        .filter(|a| a.category == Category::Storyteller)
        .map(|a| a.word.as_str())
        .collect();
    assert_eq!(
        group,
        BTreeSet::from([
            "app:storyteller",
            "nvidia",
            "pkg:docker-compose-v2",
            "pkg:docker.io"
        ])
    );
    assert_eq!(Category::Storyteller.shelf(), Shelf::Apps, "not an add-on");
    let st = apps.iter().find(|a| a.word == "app:storyteller").unwrap();
    assert_eq!(
        (st.source, st.state, st.name.as_str()),
        (Source::Docker, State::Installed, "Storyteller")
    );
    assert_eq!(st.kind, "E-books with their audiobooks");
    assert_eq!(actions(st), [Action::Uninstall]);
    // The toolkit can be installed from here, never left off: its choice is the driver's too.
    let tk = apps.iter().find(|a| a.word == TOOLKIT).unwrap();
    assert!(actions(tk).is_empty());
    assert_eq!(tk.kind, "Lets Docker use the graphics card");
    let mut g = f.clone();
    g.packages.remove(TOOLKIT_PACKAGE);
    let tk = list(&g).into_iter().find(|a| a.word == TOOLKIT).unwrap();
    assert_eq!(actions(&tk), [Action::Install]);
    // VLC stays where it was.
    assert_ne!(
        apps.iter().find(|a| a.word == "pkg:vlc").unwrap().category,
        Category::Storyteller
    );
    // Without an NVIDIA card, nothing to offer until it's here.
    let mut h = f.clone();
    h.nvidia = false;
    h.containers.clear();
    h.packages.remove(TOOLKIT_PACKAGE);
    let words: Vec<String> = list(&h).into_iter().map(|a| a.word).collect();
    assert!(!words.contains(&"app:storyteller".to_owned()));
    assert!(!words.contains(&TOOLKIT.to_owned()));
}

#[test]
fn docker_containers() {
    let inspected = "\
/storyteller|true|nvidia|[{\"Driver\":\"nvidia\",\"Count\":-1,\"Capabilities\":[[\"gpu\"]]}]
/db|true|runc|null
/old|false|runc|[{\"Driver\":\"\",\"Count\":-1,\"Capabilities\":[[\"gpu\"]]}]
";
    let c = containers_from(inspected);
    let got: Vec<(&str, bool, bool)> = c
        .iter()
        .map(|c| (c.name.as_str(), c.running, c.gpu))
        .collect();
    assert_eq!(
        got,
        [
            ("storyteller", true, true),
            ("db", true, false),
            ("old", false, true)
        ]
    );
    assert!(containers_from("").is_empty());
}

/// Removing Docker names what's running. Removing the toolkit, what's on the GPU, and anything
/// else, nothing.
#[test]
fn what_a_removal_would_stop() {
    let c = containers_from(
        "/storyteller|true|nvidia|null\n/db|true|runc|null\n/old|false|runc|null\n",
    );
    let goes = |p: &[&str]| p.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    let docker = removal_warnings(&goes(&["docker.io", "containerd"]), &c);
    assert_eq!(docker.len(), 1);
    assert!(
        docker[0].starts_with("Running in Docker now: storyteller, db. They stop"),
        "{docker:?}"
    );
    let gpu = removal_warnings(&goes(&["nvidia-container-toolkit"]), &c);
    assert_eq!(gpu.len(), 1);
    assert!(
        gpu[0].starts_with("Using the NVIDIA GPU in Docker: storyteller. It keeps running"),
        "{gpu:?}"
    );
    assert!(removal_warnings(&goes(&["vlc"]), &c).is_empty());
    assert!(removal_warnings(&goes(&["docker.io"]), &[]).is_empty());
}

/// Ubuntu's own snaps aren't yours: those in its seed, the base and system snaps, and
/// Livepatch. The rest are.
#[test]
fn which_snaps_are_yours() {
    let seed = "snaps:\n  -\n    name: core24\n    channel: latest/stable\n  -\n    name: snap-store\n    file: snap-store_1.snap\n";
    assert_eq!(seeded(seed), ["core24", "snap-store"]);
    let list = "\
Name                 Version   Rev   Tracking       Publisher    Notes
bare                 1.0       5     latest/stable  canonical**  base
canonical-livepatch  v11.1.3   428   latest/stable  canonical**  -
core22               20250923  2139  latest/stable  canonical**  base
docker               28.4.0    3265  latest/stable  canonical**  -
snap-store           0+git     1270  2/stable       canonical**  -
snapd                2.72      25202 latest/stable  canonical**  snapd
spotify              1.2.74    88    latest/stable  spotify**    -
";
    assert_eq!(your_snaps(list, &seeded(seed)), ["docker", "spotify"]);
    assert!(your_snaps("", &[]).is_empty());
}

/// Removing Docker's snap warns like removing its .deb.
#[test]
fn removing_dockers_snap_warns_too() {
    let c = containers_from("/storyteller|true|nvidia|null\n");
    let w = removal_warnings(&["snap:docker".to_owned()], &c);
    assert_eq!(w.len(), 1);
    assert!(
        w[0].starts_with("Running in Docker now: storyteller"),
        "{w:?}"
    );
    assert!(removal_warnings(&["snap:spotify".to_owned()], &c).is_empty());
}

/// A launcher's categories pick the heading, in a fixed order.
#[test]
fn categories_from_launchers() {
    let c = |s: &str| from_desktop(&s.split(';').map(str::to_owned).collect::<Vec<_>>());
    assert_eq!(
        c("GNOME;GTK;System;Development;Emulator;"),
        Category::Development
    ); // Boxes
    assert_eq!(c("Network;FileTransfer;Game;"), Category::Games); // Steam
    assert_eq!(c("Network;InstantMessaging;"), Category::Internet); // Discord
    assert_eq!(c("AudioVideo;Player;Recorder;"), Category::Media); // VLC
    assert_eq!(c("Office;"), Category::Office); // Obsidian
    assert_eq!(c("Utility;Archiving;"), Category::System); // Backups
    assert_eq!(c(""), Category::Other);
    let entry = "[Desktop Entry]\nName=VLC\nCategories=AudioVideo;Player;\n[Desktop Action new]\nCategories=Nope;\n";
    assert_eq!(desktop_categories(entry), ["AudioVideo", "Player"]);
    assert!(desktop_categories("[Desktop Entry]\nName=x\n").is_empty());
}

/// Every maker's app has its category.
#[test]
fn every_makers_app_has_a_category() {
    for (word, _) in apps::APP_PARTS {
        assert!(
            MAKER_CATEGORIES.iter().any(|(w, _)| w == word),
            "{word} has no category"
        );
    }
}

/// Installed with no launcher: an add-on, a command-line tool when it has a command. Not
/// installed: as remembered, else apt's section.
#[test]
fn which_apps_are_add_ons() {
    let mut f = Facts::default();
    f.lists.ubuntu = "vlc\nrclone\nfonts-roboto\ngnome-backgrounds\nfonts-noto\n".into();
    for p in ["vlc", "rclone", "fonts-roboto"] {
        f.packages.insert(p.into());
    }
    f.desktop
        .insert("vlc".into(), ("VLC media player".into(), None));
    f.categories
        .insert("pkg:vlc".into(), vec!["AudioVideo".into()]);
    f.commands.insert("rclone".into());
    f.remembered
        .insert("pkg:gnome-backgrounds".into(), Category::Codecs);
    f.sections
        .insert("fonts-noto".into(), "universe/fonts".into());
    let cat = |id: &str| {
        list(&f)
            .into_iter()
            .find(|a| a.id == id)
            .map(|a| a.category)
            .unwrap()
    };
    assert_eq!(cat("vlc"), Category::Media);
    assert_eq!(cat("rclone"), Category::Tools);
    assert_eq!(cat("fonts-roboto"), Category::Codecs);
    assert_eq!(cat("gnome-backgrounds"), Category::Codecs); // uninstalled, remembered
    assert_eq!(cat("fonts-noto"), Category::Codecs); // never here: its section
    assert_eq!(Category::Tools.shelf(), Shelf::AddOns);
    assert_eq!(Category::Media.shelf(), Shelf::Apps);
}

/// The remembered list, apt's sections, and what counts as a command.
#[test]
fn remembered_sections_and_commands() {
    let mut r = std::collections::BTreeMap::new();
    r.insert("pkg:rclone".to_owned(), Category::Tools);
    r.insert("flatpak:org.gnome.Music".to_owned(), Category::Media);
    assert_eq!(remembered(&remembered_text(&r)), r);
    assert!(remembered("pkg:x nonsense\n\ngarbage\n").is_empty());
    let shown = "Package: rclone\nVersion: 1\nSection: net\n\nPackage: fonts-noto\nSection: universe/fonts\n";
    let s = sections_from(shown);
    assert_eq!(s["rclone"], "net");
    assert_eq!(s["fonts-noto"], "universe/fonts");
    assert_eq!(from_section("universe/fonts"), Category::Codecs);
    assert_eq!(from_section("universe/admin"), Category::Tools);
    assert!(has_command("/.\n/usr\n/usr/bin\n/usr/bin/rclone\n"));
    assert!(has_command(
        "/usr/libexec/docker/cli-plugins/docker-compose\n"
    ));
    assert!(!has_command(
        "/usr\n/usr/bin\n/usr/share/fonts/x.ttf\n/usr/bin/sub/x\n"
    ));
}

/// The Add-ons page's switch saves it for every computer: off is a "-uuid" line in
/// setup/gnome-extensions.txt (dot install downloads it but leaves it off), on takes the "-"
/// away. The rest of the file, its comment column included, stays as it was.
#[test]
fn switching_an_extension_off_and_on_again() {
    let uuid = "caffeine@patapon.info";
    let list = "# GNOME Shell extensions\nblur-my-shell@aunetx\ncaffeine@patapon.info          # keeps the screen on\n\n# These come with Ubuntu:\n# tiling-assistant@ubuntu.com\n";
    let off = extensions_after_switch(list, uuid, false);
    assert_eq!(
        off,
        list.replace(
            "\ncaffeine@patapon.info          #",
            "\n-caffeine@patapon.info         #"
        )
    );
    assert!(lines(&off).any(|l| l.id == uuid && l.off));
    assert!(lines(&off).any(|l| l.id == "blur-my-shell@aunetx" && !l.off));
    // Off twice is still one "-". On again is as it was.
    assert_eq!(extensions_after_switch(&off, uuid, false), off);
    assert_eq!(extensions_after_switch(&off, uuid, true), list);
    assert_eq!(extensions_after_switch(list, uuid, true), list);
}

#[test]
fn switches_flipped_together_are_all_saved() {
    let t = tempfile::tempdir().unwrap();
    let file = t.path().join("gnome-extensions.txt");
    let ids: Vec<String> = (0..16).map(|n| format!("ext{n}@x")).collect();
    for _ in 0..20 {
        std::fs::write(&file, ids.join("\n") + "\n").unwrap();
        std::thread::scope(|s| {
            for id in &ids {
                s.spawn(|| save_switch(&file, id, false).unwrap());
            }
        });
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(lines(&text).filter(|l| l.off).count(), ids.len(), "{text}");
    }
}
