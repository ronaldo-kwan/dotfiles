[README](../README.md) · [New computer](new-computer.md) · **Apps** · [Brave on your phone](brave-phone.md) · [Maintenance](maintenance.md) · [Use it yourself](use-it-yourself.md) · [Files](files.md)

# Apps

Which apps the setup installs, where each comes from, and the system parts that come with them.

**Contents**

- [Installing the apps](#installing-the-apps)
- [The Apps page](#the-apps-page)
- [Where each app comes from](#where-each-app-comes-from)
- [What else it sets up](#what-else-it-sets-up)
- [Steam](#steam)
- [Obsidian](#obsidian)
- [GNOME extensions](#gnome-extensions)

## Installing the apps

`dot apps` installs the apps that need root and extra setup, so `dot install` leaves them out. It skips anything already installed.

```bash
dot apps              # one question: Yes to everything, or a checklist
dot apps --yes        # Yes to everything without asking (--all and -y work too)
dot apps --dry-run    # only checks the downloads, installs nothing
```

It asks for your password once (GNOME's dialog, or in a terminal without a desktop, sudo), for the app's root helper, which does only a fixed list of things ([details](maintenance.md#the-rust-app)). In the window, **Health**'s fix for missing apps shows the same checklist.

It first asks whether to answer Yes to everything. Choose **Let me choose** to get one checklist of the apps not yet installed: all pre-ticked, <kbd>Space</kbd> unticks, <kbd>Enter</kbd> starts. The codecs' font licence is a checkbox in it.

> [!NOTE]
> **If the computer's clock is wrong** by more than 5 minutes (common in a VM resumed from a saved state), installs would fail with "Release file … is not valid yet". The script checks the clock against the internet first and offers to fix it. If another software update is already running, it waits for it instead of failing.

## The Apps page

In the window, two lines of the sidebar list what's on this computer or saved: **Apps**, every app the dotfiles know of and the ones you installed yourself that they don't, and **Add-ons**, what has no window of its own: Ubuntu packages without a launcher (codecs, fonts, sounds, wallpapers, plugins, and command-line tools such as `rclone`) and the **GNOME Extensions** from `setup/gnome-extensions.txt`. Neither has a count or a warning: what needs doing shows on the **Health** page, with the setup jobs (the NVIDIA driver, Steam and Docker on the NVIDIA card, Docker without sudo, the weekly updates, the login screen, the firewall) and the rest of the health check.

**Group by** lays the page out one of two ways, with a heading for each:

- **Kind** (the default). Apps: **AI**, **Development**, **Games**, **Internet**, **Media**, **Office and Notes**, **System**, **Storyteller** (Storyteller with what it runs on: Docker, Docker Compose and the NVIDIA Container Toolkit, which has **Install** when it's missing but no **Remove**, since it comes with the NVIDIA driver's choice), and **Other** for what fits none. Add-ons: **Codecs, Fonts and Sounds**, **Command-Line Tools** and **GNOME Extensions**. An app's kind comes from its launcher's `Categories=` line (the makers' apps have theirs in `applist.rs`). An installed Ubuntu package with no launcher is an add-on, a command-line tool when it has a command (in `/usr/bin` and the like). The page remembers each app's kind in `~/.cache/dotfiles/app-categories`, so one you remove keeps its place, and one never seen here is guessed from its Debian section.
- **Where From**: their makers, Ubuntu's repositories (packaged and shipped by Ubuntu, though each app's own developers write it), Flathub, the Snap Store, elsewhere (a PPA or a downloaded `.deb`), in Docker (Storyteller: a container from its maker's image), and for the extensions extensions.gnome.org. The Snap Store lists the snaps you installed yourself (shown only when there are some): not Ubuntu's own, which are those it installed with the system (listed in `/var/lib/snapd/seed/seed.yaml`), the base and system snaps, Livepatch, and the themes and libraries other snaps use. No list saves snaps, so they're only on this computer.

Under each heading are cards, two to a line, by name. Each has the app's icon, its name and what kind of app it is, as its launcher's `GenericName` or the comment in its list says ("Web browser", "E-book reader"), or for an add-on what it is. An app that isn't on this computer is faded, with **Install**: an offer, never a warning. The only tags are grey: **Not saved** (installed here, but new computers don't get it) and **Removed here** (saved, but you removed it from this computer). The **⋯** menu has **Details** and **Remove…**, or says **Ubuntu needs it**. A search box searches the page, the kinds too ("browser" finds the web browsers). An extension's card has a switch that turns it on or off [for every computer](#gnome-extensions), or **Install** when it isn't downloaded (it runs `dot install`, which installs the saved extensions).

Clicking an app opens its **details** in a dialog: its icon, name, what it is and where it comes from, its button (**Install**, or **Open** when it has a window and the trash), then where it stands on this computer (with its version), whether new computers get it and from which list, where it comes from and as what (a `.deb`, a Flatpak, a snap), its package, its size on disk, how it's updated, its category, and its website (Flathub's or the Snap Store's page for those, or a package's own homepage, if it names one). They come from `dpkg-query`, `flatpak info` or `snap list` when the dialog opens. A GNOME extension's details come from `gnome-extensions info`: what it does, its version, its ID and its website, with **Download** (which runs `dot install`) or **Turn On** when it isn't installed and on, and **Settings** when it has its own.

**Install** and **Remove** only change this computer. **Save** and an extension's switch change what every computer gets, once you save to GitHub:

- **Install** goes through `dot apps` for that one app (its maker's source is checked as usual), or Flathub for a Flatpak app.
- **Save** is on an app that's only on this computer, when new computers can get it from a list: it adds the app to `setup/apt-packages.txt` (only when Ubuntu's own archive has it) or `setup/flatpaks.txt` (only when it came from Flathub). A snap, a PPA's package or a downloaded `.deb` has no **Save**.
- **Remove** first shows what apt would remove with it, and asks. A Flatpak app's own files in `~/.var/app` stay. A snap is removed with `snap remove`, and snap keeps a copy of its data for 31 days (`snap saved`).
- When what apt would remove includes Docker (`docker.io`), the question names the containers running in it, which stop. When it includes the NVIDIA Container Toolkit, it names the containers on the GPU, which won't start again without it. Their images and volumes stay in `/var/lib/docker`.
- Nothing Ubuntu's own desktop needs can be removed here: removing it would also remove the login screen and the desktop (`gdm3`, `gnome-shell`, `ubuntu-desktop-minimal`), and Ubuntu's release upgrade goes by those packages to tell which Ubuntu this is. Such an app (GNOME's sounds, `sound-theme-freedesktop`, on a standard install) has no **Remove**: its menu says **Ubuntu needs it**. The page works this out from apt's dependency tree when it opens, and removing asks apt again first and refuses if the desktop would go.
- A saved app you remove stays saved, so new computers still get it. This computer remembers that you removed it, in its own `~/.config/dotfiles/choices`, as a `-pkg:vlc` line (the same file the website's choices go in). `dot install`, `dot apps` and `dot check` then leave it off this computer. **Install** takes the line out again.

What new computers get is `setup/apt-packages.txt`, `setup/flatpaks.txt` and dot apps' own list: **Save** adds to the first two, and you edit them to take something off (see [Keeping things up to date](maintenance.md)). Nothing asks you to save an app that's only on this computer.

## Where each app comes from

Each app comes from its maker's official source, so `sudo apt upgrade` keeps it updated. For Chrome, Brave Origin, VS Code, Claude Desktop, Claude Code, ChatGPT and ONLYOFFICE, the maker's signing key is checked against a fixed fingerprint (Brave's key file holds its three release keys, and must hold exactly those), and the source's package list must be signed with it, before the source is added (in dry runs too, so the GitHub check notices a changed key). Proton's setup package is checked the same way: Proton's package list must be signed with its key (fixed fingerprint), and the setup package must match the checksum that list gives. If ONLYOFFICE is installed without its update source (for example from a downloaded `.deb`), the script offers to add the source.

If a maker changes its download link, update the script. The table shows the manual way.

| App | Where to get it | Package |
|---|---|---|
| Google Chrome | Google's apt source, `dl.google.com/linux/chrome-stable/deb` (the same source Chrome's own `.deb` from google.com/chrome sets up) | `google-chrome-stable` |
| Brave Origin | Brave's apt source, `brave-browser-apt-release.s3.brave.com` (key from the same address, `brave-browser-archive-keyring.gpg`, the same source and files as brave.com/origin/linux, and regular Brave's). Free on Linux | `brave-origin` |
| VS Code | Microsoft's apt source, `packages.microsoft.com/repos/code` (the same source VS Code's own `.deb` from code.visualstudio.com sets up) | `code` |
| Claude Desktop | claude.ai/download | `claude-desktop` |
| Claude Code | Anthropic's apt source, `downloads.claude.ai/claude-code/apt/stable` (key from `downloads.claude.ai/keys/claude-code.asc`) | `claude-code` |
| ChatGPT (with Codex) | OpenAI's apt source, `persistent.oaistatic.com/codex-app-prod/linux/deb` (OpenAI ships the key inside its `.deb`, and a copy is in [`setup/keys/chatgpt.asc`](../setup/keys/chatgpt.asc)) | `chatgpt` |
| Proton VPN | protonvpn.com/download (Linux, Ubuntu) | `proton-vpn-gnome-desktop` |
| OBS Studio | `sudo add-apt-repository ppa:obsproject/obs-studio` | `obs-studio` |
| ONLYOFFICE | ONLYOFFICE's update source (key from download.onlyoffice.com/GPG-KEY-ONLYOFFICE) | `onlyoffice-desktopeditors` |
| Steam | Ubuntu's own package, and needs 32-bit support: `sudo dpkg --add-architecture i386` | `steam-installer` |
| Ubuntu apps | `sudo apt install` the packages in [`setup/apt-packages.txt`](../setup/apt-packages.txt) | see the file |
| Development tools (the **dev** choice: off on the website, on with no choices) | `sudo apt install` the packages in [`setup/dev-packages.txt`](../setup/dev-packages.txt): Rust and GTK 4's development files, to build the dot app itself. Then `cargo install` puts cargo-deb in `~/.cargo/bin`, at the version the release build uses (`CARGO_DEB_VERSION` in `.github/workflows/release.yml`). The health check also says if Ubuntu's Rust is older than the `rust-version` in `Cargo.toml`: only Ubuntu's updates bring a newer one, so the dot app doesn't install another Rust | see the file |

## Brave Origin's settings

`dot apps` also puts [`system/etc/brave/policies/managed/dotfiles.json`](../system/etc/brave/policies/managed/dotfiles.json) in `/etc/brave/policies/managed/`, where Brave reads settings an administrator sets. They apply from Brave's next start, show at `brave://policy`, and are locked in Brave's own settings (with a "managed by your organization" note). Shields' ad blocking and fingerprinting levels are left at Brave's defaults: "aggressive" and "strict" break sites.

| Setting | Value | Why |
|---|---|---|
| `BraveP3AEnabled`, `BraveStatsPingEnabled`, `BraveWebDiscoveryEnabled`, `MetricsReportingEnabled` | off | No product analytics, daily usage ping, Web Discovery Project or diagnostic reports sent to Brave |
| `BraveGlobalPrivacyControlEnabled` | on | Tells sites not to sell or share your data (a legal opt-out in some places) |
| `BraveDeAmpEnabled`, `BraveDebouncingEnabled`, `BraveTrackingQueryParametersFilteringEnabled` | on | Skips Google's AMP pages and tracking redirects, and strips tracking parts (like `fbclid`) from links |
| `BraveReduceLanguageEnabled` | on | Shares less about your languages, which sites use to tell people apart |
| `BlockThirdPartyCookies` | on | No cookies from other sites embedded in a page |
| `WebRtcIPHandling` | `default_public_interface_only` | Video calls still work, but sites can't see your local network addresses (with Proton VPN on, only the VPN's) |
| `BackgroundModeEnabled` | off | Closing Brave quits it, instead of leaving it running |
| `AutofillCreditCardEnabled` | off | Card numbers aren't saved in the browser |
| `BraveAIChatEnabled`, `BraveLocalAIEnabled`, `BraveRewardsDisabled`, `BraveWalletDisabled`, `BraveVPNDisabled`, `BraveNewsDisabled`, `BraveTalkDisabled`, `BravePlaylistEnabled` | all off | Leo (AI), Rewards and its ads, the crypto wallet and Web3, the VPN, Brave News, Brave Talk and Playlist. Origin leaves these out already (only Web3, Leo and AI innovations are left as empty entries in its settings menu). This keeps them off if an update brings one back, and in regular Brave too, which reads the same folder |

`brave://policy` lists `AutofillCreditCardEnabled` as deprecated: Chromium is moving it into a newer `AutofillSettings` policy. It still applies (cards aren't saved). Once `AutofillSettings`' format is documented, switch to it. If a future Brave drops the old one, `brave://policy` shows it as unknown.

To change one, edit the file and run `dot apps`. `dot check` shows ✘ until the computer has the saved version.

### Your search engines and what opens on start

The search engines you pick in Brave's settings (**Settings → Search engine**, for normal and for private windows) are saved by `dot push` with your other Brave settings, and follow you to a new computer:

- **Private windows:** saved and put back like the settings below. Brave's built-in engines (Google, Brave, DuckDuckGo, Bing and the rest) have the same ID on every computer, but one you added yourself is only on this one, so another computer would use Brave's default there.
- **Normal windows:** Brave guards this one against changes from outside (written into its settings file, it's replaced with Google), so `dot push` saves the engine itself (its name and addresses, as Brave has them) and `dot apps` makes it a *recommended* policy in `/etc/brave/policies/recommended/`: Brave starts with it, and you can still change it. Brave shows "Your administrator recommends a specific value" next to it. A computer where you haven't picked one keeps the saved one when you `dot push`.

**What Brave opens on start** (**Settings → Get started → On startup**: the new tab page, where you left off, or pages of your choice) is guarded the same way, so it's saved by `dot push` and made a recommended policy (`RestoreOnStartup`) by `dot apps` too. If you choose pages, their addresses are saved as well (`RestoreOnStartupURLs`), and so go in this repo, which is public.

Suggestions as you type go to the engine you picked (turn off **Improve search suggestions** to keep them on the computer).

### Your extensions and themes

`dot push` saves which extensions and themes you added from the Chrome Web Store: their names and IDs only, never what they store (your Bitwarden vault stays in Bitwarden). They go in this repo, which is public. They aren't installed for you, so nothing is forced on: on a computer that doesn't have them, `dot check` lists them ("Brave extensions you saved that aren't added here") and offers to open their store pages in Brave, where you click **Add to Brave**. A theme applies as soon as it's added. Their pinned icons come back by themselves once they're added.

If you remove one, the next `dot push` shows it leaving the list. One a computer never had stays on the list, so you can `dot push` from it before adding them.

### Your own Brave settings

For Brave on your phone, which can't get these from the dotfiles, see [Brave on your phone](brave-phone.md).


What you change in Brave's own settings (not the locked ones above) is saved by `dot push`, like your desktop settings, into [`setup/apps/brave-settings.json`](../setup/apps/brave-settings.json). `dot check` and the weekly reminder show it as unsaved when Brave's settings differ from the saved ones, and `dot install` puts them back on a new computer, or after `dot pull`.

Only an allowlist is saved, in [`crates/dot-core/src/ubuntu/brave.rs`](../crates/dot-core/src/ubuntu/brave.rs): the bookmarks bar, light or dark mode and theme colour, vertical tabs, the address bar and toolbar buttons, the sidebar's on/off (not its items), the new tab page's clock, stats and background (Brave's images, a colour, or one of yours: the file name is saved, and `dot install` copies the image itself from the dotfiles' [`setup/wallpaper/`](../setup/wallpaper/), so pick one of those for it to follow you. With any other, a new computer keeps Brave's background), closing-window and last-tab behaviour, address bar suggestions, the toolbar (the home and forward buttons, what's pinned in **Customize toolbar**, which extensions' icons are pinned, tab search and the split-tab button), rounded corners, the new tab page's shortcuts (whether they're shown, and the ones you added yourself: their titles and addresses, which go in this repo and so are public, not the ones Brave fills in from your history), the home button, spell check and languages, translation (on or off, the languages to always translate and to never translate, and what to translate into, not the sites you said never to translate), downloads (where to, and whether to ask), HTTPS mode, fonts, the defaults for every site (for example, block notifications), and Shields' levels for every site: trackers and ads (standard or aggressive), fingerprinting, HTTPS upgrades and cookies (the settings in **Settings → Shields**, but a level you set for one site isn't saved). Content filtering (**Settings → Shields → Content filtering**, `brave://settings/shields/filters`) is saved too: which filter lists are on or off, your own filters, and the lists you added by address (only the address and whether it's on, and Brave downloads the list again). Brave keeps each list only by its ID, so `dot push` saves its name next to it, for you to read (from the list catalog Brave downloads, or a subscribed list's own title). The name isn't put back. Your own filters and those addresses go in this repo, which is public. Brave keeps these in its `Local State` file (next to the profile's `Default` folder, and shared by every profile), not with the other settings, so only these entries are read from it and written back into it, and the rest of it (including the key your saved passwords are encrypted with) stays as it is. Developer mode, on the same page, isn't saved: Brave guards it against changes from outside. Brave keeps Strict fingerprinting only until it restarts, even when you set it in its own settings, so a restore gives what Brave itself would show. Nothing else in Brave's settings file is: your account and sync details, open and pinned tabs, history, and the settings you've changed for single sites (which list sites you visit) stay on the computer. Counters and records Brave keeps for itself are left out too, so they don't show as changes.

Brave rewrites its settings file while it's open and when it closes, so `dot install` puts them back only when Brave is closed (it says so if not). They apply from Brave's next start. The first time, the files Brave had are kept as `Preferences.orig` and `Local State.orig` next to them.

## What else it sets up

| Part | What it does |
|---|---|
| **NVIDIA graphics driver** | Only on computers with an NVIDIA card. Runs Ubuntu's `sudo ubuntu-drivers install`, which picks the right driver for the card and works with Secure Boot. Restart afterwards |
| **Steam on the NVIDIA card** | Installs the 32-bit NVIDIA library that matches the driver (many games need it), and a copy of Steam's shortcut that asks for the NVIDIA card (and is named Steam, not Ubuntu's "Install Steam"). Quit Steam fully first if it's open |
| **Docker on the NVIDIA card** | Only on computers with an NVIDIA card and Docker (`docker.io` is in the Ubuntu apps list). Installs NVIDIA's Container Toolkit from NVIDIA's own update source (`nvidia.github.io/libnvidia-container`, the same `nvidia-container-toolkit.list` NVIDIA's install steps write, and its key is checked against a fixed fingerprint, and the source's list must be signed with it), then adds its runtime to Docker's settings (`sudo nvidia-ctk runtime configure --runtime=docker`, which writes `/etc/docker/daemon.json`) and restarts Docker, which restarts its containers. Containers then use the card with `docker run --gpus all …`. Skipped when Docker already has the runtime |
| **Docker without sudo** | When Docker (`docker.io`) is installed or in the Ubuntu apps list: adds you to the `docker` group (`sudo usermod -aG docker $USER`), so `docker` works without sudo from your next login. Being in that group is as good as root on this computer, as Docker's own docs say |
| **Storyteller** | Only on computers with an NVIDIA card and Docker, after the two Docker steps above. [Storyteller](https://storyteller-platform.gitlab.io/storyteller) reads e-books along with their audiobooks, in your browser at `http://localhost:8001`. Its settings are [`setup/apps/storyteller/compose.yaml`](../setup/apps/storyteller/compose.yaml) (its CUDA image, on the NVIDIA card, and `${HOME}` makes it work for any user name). The first time, it makes a secret key in `~/apps/storyteller/STORYTELLER_SECRET_KEY.txt`, readable only by you and never saved in the repo (an existing key is kept: Storyteller needs the same one to read what it saved), and the library folder `~/apps/storyteller/data`, which is yours to back up. A library and key from before, in `~/Documents/Storyteller` and `~/storyteller`, are moved there first. Then it starts `docker compose up -d` in the background: the image is several GB, and what Docker says goes in `~/.cache/dotfiles/storyteller.log`. Until your next login after being added to the `docker` group, it runs Docker through `sg docker`. On the **Apps** page, **Remove** takes away its container and image, but the library and the key stay |
| **Codecs** | `ubuntu-restricted-extras` (in the Ubuntu apps list) includes Microsoft's fonts, whose licence normally stops the install with a full-screen prompt. The script asks about it as a normal question instead (Yes to everything accepts it) |
| **Firewall** | Turns on Ubuntu's firewall (`ufw`) so other devices can't connect in. Everything you start yourself (browsing, Steam, updates) works as before, and qBittorrent's listening port stays open |
| **Cloudflare DNS** | Looks up every name through Cloudflare's DNS (`1.1.1.1`, `1.0.0.1` and their IPv6 addresses) instead of the network's own, encrypted with DNS over TLS so the network and your internet provider can't see or change the lookups. It's a drop-in for Ubuntu's DNS service, systemd-resolved: `/etc/systemd/resolved.conf.d/dotfiles-dns.conf`, with `Domains=~.` so it's used for every name. Strict: on a network that blocks encrypted DNS (some hotels and offices), lookups fail until you delete that file and run `sudo systemctl restart systemd-resolved`. Proton VPN, while it's on, uses its own DNS as well |
| **Snap Firefox removal** | Removes the Snap Firefox and Ubuntu's `firefox` package (which would bring the Snap back), because this setup uses the Flathub Firefox. Only if the Flathub Firefox is installed |
| **Login screen** | The same look as the desktop: a blurred, darkened copy of the wallpaper ([`setup/wallpaper/login-blurred.jpg`](../setup/wallpaper/login-blurred.jpg), copied to `/usr/share/backgrounds/dotfiles/`, since the login screen can't read your home folder), the dark theme, blue accent and Roboto (taken from `setup/gnome-desktop.dconf`). GNOME's usual way, using Ubuntu's own login-screen settings: `/etc/dconf/db/gdm.d/90-dotfiles`, and `/etc/dconf/profile/gdm` (Ubuntu's profile plus `system-db:gdm`). Shows from the next login screen. |
| **Weekly updates and monthly clean-up** | See [Keeping things up to date](maintenance.md#weekly-updates-and-monthly-clean-up) |

Handy commands:

```bash
sudo ufw status verbose                        # firewall rules
resolvectl status                              # which DNS servers are used, and if encrypted (+DNSOverTLS)
sudo ufw allow <port>                          # open another port
sudo ufw disable                               # firewall off
sudo snap remove firefox && sudo apt remove firefox   # Snap Firefox removal, by hand
```

## Steam

> [!NOTE]
> Steam's files aren't in this repo on purpose. `~/.steam` holds your Steam sign-in, games and Steam's own program files.

On a new computer, install Steam, sign in, and reinstall your games. Steam Cloud brings back saves for games that support it.

## Obsidian

Your **notes** aren't in this repo. They're in their own private repo, `obsidian-vault`, at `~/Documents/Obsidian Vault`. `dot push` saves changes to your notes along with `~/code/github/dotfiles` (with its own message, "Update notes"):

```bash
dot push
```

What `dot install` does for Obsidian:

- Clones the `obsidian-vault` repo to `~/Documents/Obsidian Vault` if it isn't there. This needs `gh auth login` first.
- Adds your Obsidian settings (Catppuccin theme, hidden ribbon, core plugins, which community plugins are on) from `setup/apps/obsidian/` if the vault has none yet.
- Adds the vault to Obsidian's list, so Obsidian opens straight into it. Obsidian must be installed and closed for that. Otherwise choose **Open folder as vault** once.

> [!NOTE]
> Community plugins themselves aren't saved here, only the list of them (`community-plugins.json`). Their program files can be megabytes, and their own settings (`data.json`) can hold API keys or sign-ins, while this repo is public. On a new computer, install them again from **Settings → Community plugins**. Your private notes repo can keep the whole `.obsidian` folder, plugins included: `dot push` saves it there.

The [secret check](maintenance.md#secret-check-before-commits) also guards commits in the notes repo.

## GNOME extensions

`dot install` installs and enables the extensions in [`setup/gnome-extensions.txt`](../setup/gnome-extensions.txt) (Alphabetical App Grid, Blur my Shell, Caffeine, Clipboard Indicator) and restores their settings. It also sets exactly which extensions are on or off, including Ubuntu's built-in ones: Ubuntu Dock, desktop icons and web search are off. They start after you log out and back in. The switch on an extension's card on the **Add-ons** page turns it on or off for every computer: off makes its line `-uuid` in `setup/gnome-extensions.txt`, a change to save like any other. Once it's on GitHub, `dot install` on another computer still downloads it but leaves it off (and switches it off if it's on), and Health doesn't ask for it. Switching it back on takes the `-` away.

**Blur my Shell** gives the glass look: a blurred top bar, overview, app grid and lock screen, and frosted Ghostty windows. Ghostty's background is 85% opaque (`background-opacity` in its config) and Blur my Shell blurs what's behind it, and it's set to keep the window itself, and so the text, fully solid (`opacity=255` under `[blur-my-shell/applications]` in [`setup/gnome-extension-settings.dconf`](../setup/gnome-extension-settings.dconf)). The top bar goes solid while a window touches it (a maximised or full-screen one: `override-background-dynamically` under `[blur-my-shell/panel]`) and is blurred again when it moves away. The overview (Super) has its own, darker style, `pipeline_overview`: the same blur with a 60% layer of Catppuccin's base colour, so less of the wallpaper shows through. It's defined in `pipelines` under `[blur-my-shell]`, next to Blur my Shell's built-in styles (the setting holds them all). To change how dark it is, edit the last number in `(0.1176, 0.1176, 0.1804, 0.6)`. It's also the app grid's background. Its per-app blur is marked experimental by its author. It switches itself off in Power Saver mode. The lock screen uses the overview's darker style too, and shows no notifications (`show-in-lock-screen=false`, but they're all there after unlocking).

To add another extension, put its ID in that file. The ID is shown on its extensions.gnome.org page, or by `gnome-extensions list`.
