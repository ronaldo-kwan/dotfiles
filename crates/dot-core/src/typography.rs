//! Typography: the same fonts in every app. The dotfiles use three:
//! Roboto for text, Roboto Mono for monospace, and RobotoMono Nerd Font in the terminals
//! and the code editor. Each app's own setting is compared with what the dotfiles set for
//! it, read from the dotfiles' own files (setup/*.dconf, home/…, setup/apps/…), so changing
//! a font there changes what the check expects. The health check's Typography section uses
//! these. Reading the live values (gsettings, fc-match, the apps' files) is its job.

use serde_json::Value;

/// One setting that isn't what the dotfiles set: what it is ("text"), what it is now, and
/// what the dotfiles set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Off {
    pub what: String,
    pub has: String,
    pub want: String,
}

/// Compares settings: (what, has now, what the dotfiles set). A setting the dotfiles don't
/// set (want None) isn't compared. One that's missing now counts as "not set".
pub fn compare(settings: &[(&str, Option<String>, Option<String>)]) -> Vec<Off> {
    settings
        .iter()
        .filter_map(|(what, has, want)| {
            let want = want.as_ref()?;
            let has = has.clone().unwrap_or_else(|| "not set".into());
            (has != *want).then(|| Off {
                what: (*what).into(),
                has,
                want: want.clone(),
            })
        })
        .collect()
}

/// A ✘ line for an app whose fonts are off: "Fonts in VS Code: the editor is Ubuntu Mono,
/// not RobotoMono Nerd Font" (the window shows what's before the colon as the title).
pub fn describe(app: &str, offs: &[Off]) -> String {
    let parts: Vec<String> = offs
        .iter()
        .map(|o| format!("{} is {}, not {}", o.what, o.has, o.want))
        .collect();
    format!("Fonts in {app}: {}", parts.join(", and "))
}

/// A ✔ line: the fonts an app uses, each once, in order: "GNOME: Roboto 11, Roboto Mono 11,
/// Roboto Bold 11".
pub fn fine(app: &str, wants: &[Option<String>]) -> String {
    let mut seen: Vec<&str> = Vec::new();
    for w in wants.iter().flatten() {
        if !seen.contains(&w.as_str()) {
            seen.push(w);
        }
    }
    let mut chars = app.chars();
    let app: String = chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default();
    format!("{app}: {}", seen.join(", "))
}

/// A key's value in a dconf file (as `dconf dump` writes it), in a [section]: quotes
/// taken off strings.
pub fn dconf_value(text: &str, section: &str, key: &str) -> Option<String> {
    let mut inside = false;
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            inside = name == section;
        } else if inside && let Some(v) = line.strip_prefix(key).and_then(|r| r.strip_prefix('=')) {
            return Some(unquote(v));
        }
    }
    None
}

/// A gsettings or dconf value without its quotes: 'Roboto 11' → Roboto 11.
pub fn unquote(value: &str) -> String {
    let v = value.trim();
    v.strip_prefix('\'')
        .and_then(|v| v.strip_suffix('\''))
        .unwrap_or(v)
        .to_owned()
}

/// A key's value in Ghostty's config (`font-family = RobotoMono Nerd Font`): the last one
/// wins, as in Ghostty.
pub fn ghostty_value(text: &str, key: &str) -> Option<String> {
    text.lines()
        .rev()
        .filter_map(|l| {
            let (k, v) = l.split_once('=')?;
            (k.trim() == key).then(|| v.trim().trim_matches('"').to_owned())
        })
        .find(|v| !v.is_empty())
}

/// What fontconfig prefers for each generic family (sans-serif, monospace…), from a
/// fonts.conf's <alias><family>…</family><prefer><family>…</family>.
pub fn fontconfig_prefers(text: &str) -> Vec<(String, String)> {
    let family = |s: &str| -> Option<String> {
        let start = s.find("<family>")? + "<family>".len();
        let end = s[start..].find("</family>")? + start;
        Some(s[start..end].trim().to_owned())
    };
    text.split("<alias")
        .skip(1)
        .filter_map(|alias| {
            let alias = &alias[..alias.find("</alias>")?];
            let generic = family(alias)?;
            let prefer = &alias[alias.find("<prefer>")?..];
            Some((generic, family(prefer)?))
        })
        .collect()
}

/// A string at a path of keys in JSON (VS Code's settings use dotted keys of their own:
/// one key, "editor.fontFamily").
pub fn json_str(v: &Value, path: &[&str]) -> Option<String> {
    path.iter()
        .try_fold(v, |v, k| v.get(*k))?
        .as_str()
        .map(str::to_owned)
}

/// A JSON file's text as a value, also when it has // comments or trailing commas, as VS
/// Code's settings may.
pub fn json(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok().or_else(|| {
        let mut out = String::new();
        let (mut in_str, mut escaped) = (false, false);
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            if in_str {
                out.push(c);
                match (escaped, c) {
                    (true, _) => escaped = false,
                    (false, '\\') => escaped = true,
                    (false, '"') => in_str = false,
                    _ => {}
                }
            } else if c == '"' {
                in_str = true;
                out.push(c);
            } else if c == '/' && chars.peek() == Some(&'/') {
                for c in chars.by_ref() {
                    if c == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        let re = regex::Regex::new(r",(\s*[}\]])").expect("a regex");
        serde_json::from_str(&re.replace_all(&out, "$1")).ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A font's family without its style and size: "Roboto Bold 11" → "Roboto".
    fn family(font: &str) -> String {
        let words: Vec<&str> = font
            .split(' ')
            .filter(|w| {
                !w.chars().all(|c| c.is_ascii_digit()) && !["Bold", "Italic", "Medium"].contains(w)
            })
            .collect();
        words.join(" ")
    }

    /// The dotfiles agree with themselves: every app's setting names one of the three
    /// fonts, for its role (text, monospace, the terminals and the code editor).
    #[test]
    fn the_dotfiles_use_three_fonts_everywhere() {
        // CARGO_MANIFEST_DIR as the test runs (see crates/dot/tests/safe_env.rs).
        let root = std::path::PathBuf::from(
            std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo test sets it"),
        )
        .join("../..");
        let repo =
            |p: &str| std::fs::read_to_string(root.join(p)).unwrap_or_else(|e| panic!("{p}: {e}"));
        let gnome = repo("setup/gnome-desktop.dconf");
        let desktop = repo("setup/desktop-settings.dconf");
        let fonts_conf = fontconfig_prefers(&repo("home/fontconfig/.config/fontconfig/fonts.conf"));
        let ghostty = repo("home/ghostty/.config/ghostty/config");
        let vscode = json(&repo("home/vscode/.config/Code/User/settings.json")).unwrap();
        let obsidian = json(&repo("setup/apps/obsidian/appearance.json")).unwrap();
        let brave = json(&repo("setup/apps/brave-settings.json")).unwrap();
        let generic = |g: &str| {
            fonts_conf
                .iter()
                .find(|(k, _)| k == g)
                .map(|(_, v)| v.clone())
        };
        let web = |k: &str| json_str(&brave, &["webkit.webprefs", "fonts", k, "Zyyy"]);
        let i = "desktop/interface";
        let roles: [(&str, Vec<Option<String>>); 3] = [
            (
                "Roboto",
                vec![
                    dconf_value(&gnome, i, "font-name"),
                    dconf_value(&gnome, i, "document-font-name"),
                    dconf_value(&gnome, "desktop/wm/preferences", "titlebar-font"),
                    generic("sans-serif"),
                    generic("serif"),
                    generic("system-ui"),
                    json_str(&obsidian, &["interfaceFontFamily"]),
                    json_str(&obsidian, &["textFontFamily"]),
                    web("standard"),
                    web("sansserif"),
                    web("serif"),
                ],
            ),
            (
                "Roboto Mono",
                vec![
                    dconf_value(&gnome, i, "monospace-font-name"),
                    generic("monospace"),
                    json_str(&obsidian, &["monospaceFontFamily"]),
                    web("fixed"),
                ],
            ),
            (
                "RobotoMono Nerd Font",
                vec![
                    ghostty_value(&ghostty, "font-family"),
                    dconf_value(&desktop, "org/gnome/Ptyxis", "font-name"),
                    json_str(&vscode, &["editor.fontFamily"]),
                    json_str(&vscode, &["terminal.integrated.fontFamily"]),
                ],
            ),
        ];
        for (font, settings) in roles {
            for (n, s) in settings.iter().enumerate() {
                let s = s
                    .as_deref()
                    .unwrap_or_else(|| panic!("{font}: setting {n} is missing"));
                assert_eq!(family(s), font, "setting {n} for {font}: {s}");
            }
        }
    }

    #[test]
    fn dconf_values_by_section() {
        let text = "# a comment\n[desktop/interface]\nfont-name='Roboto 11'\nmonospace-font-name='Roboto Mono 11'\n\n[desktop/wm/preferences]\ntitlebar-font='Roboto Bold 11'\nnum-workspaces=4\n";
        assert_eq!(
            dconf_value(text, "desktop/interface", "font-name").as_deref(),
            Some("Roboto 11")
        );
        assert_eq!(
            dconf_value(text, "desktop/wm/preferences", "titlebar-font").as_deref(),
            Some("Roboto Bold 11")
        );
        assert_eq!(
            dconf_value(text, "desktop/wm/preferences", "font-name"),
            None,
            "only in its own section"
        );
        assert_eq!(
            dconf_value(text, "desktop/interface", "font"),
            None,
            "the whole key, not its start"
        );
        assert_eq!(
            dconf_value(text, "desktop/wm/preferences", "num-workspaces").as_deref(),
            Some("4")
        );
    }

    #[test]
    fn what_fontconfig_prefers() {
        let text = r#"<fontconfig>
  <alias binding="same">
    <family>sans-serif</family>
    <prefer><family>Roboto</family></prefer>
  </alias>
  <alias binding="same">
    <family>monospace</family>
    <prefer><family>Roboto Mono</family></prefer>
  </alias>
</fontconfig>"#;
        assert_eq!(
            fontconfig_prefers(text),
            [
                ("sans-serif".to_owned(), "Roboto".to_owned()),
                ("monospace".to_owned(), "Roboto Mono".to_owned())
            ]
        );
    }

    #[test]
    fn ghostty_keys_the_last_wins() {
        let text = "# Font\nfont-family = JetBrains Mono\nfont-family = \"RobotoMono Nerd Font\"\nfont-size = 11\n";
        assert_eq!(
            ghostty_value(text, "font-family").as_deref(),
            Some("RobotoMono Nerd Font")
        );
        assert_eq!(ghostty_value(text, "font-size").as_deref(), Some("11"));
        assert_eq!(ghostty_value(text, "font"), None);
    }

    #[test]
    fn vs_code_settings_with_comments() {
        let text = "{\n  // my font\n  \"editor.fontFamily\": \"Ubuntu Mono\", // trailing\n  \"url\": \"https://x//y\",\n}\n";
        let v = json(text).unwrap();
        assert_eq!(
            json_str(&v, &["editor.fontFamily"]).as_deref(),
            Some("Ubuntu Mono")
        );
        assert_eq!(
            json_str(&v, &["url"]).as_deref(),
            Some("https://x//y"),
            "// inside a string stays"
        );
        let brave: Value = serde_json::from_str(
            r#"{"webkit":{"webprefs":{"fonts":{"fixed":{"Zyyy":"Roboto Mono"}}}}}"#,
        )
        .unwrap();
        assert_eq!(
            json_str(&brave, &["webkit", "webprefs", "fonts", "fixed", "Zyyy"]).as_deref(),
            Some("Roboto Mono")
        );
    }

    #[test]
    fn comparing_and_the_lines() {
        let s = |v: &str| Some(v.to_owned());
        let offs = compare(&[
            ("text", s("Roboto 11"), s("Roboto 11")),
            ("monospace", s("Ubuntu Mono 13"), s("Roboto Mono 11")),
            ("title bars", None, s("Roboto Bold 11")),
            ("not set by the dotfiles", s("Anything"), None),
        ]);
        assert_eq!(
            describe("GNOME", &offs),
            "Fonts in GNOME: monospace is Ubuntu Mono 13, not Roboto Mono 11, and title bars is not set, not Roboto Bold 11"
        );
        assert_eq!(
            fine("Brave", &[s("Roboto"), s("Roboto"), s("Roboto Mono"), None]),
            "Brave: Roboto, Roboto Mono"
        );
        assert_eq!(
            fine("apps that don't name a font", &[s("Roboto")]),
            "Apps that don't name a font: Roboto"
        );
    }
}
