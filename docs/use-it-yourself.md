[README](../README.md) · [New computer](new-computer.md) · [Apps](apps.md) · [Brave on your phone](brave-phone.md) · [Maintenance](maintenance.md) · **Use it yourself** · [Files](files.md)

# Use it yourself

How to make this setup yours: fork it, swap in your own apps and settings, and give your fork its own release.

You're welcome to use or adapt this. The scripts install *my* apps and settings, so:

1. **Fork** this repo, then in your fork edit:
   - `setup/git-identity`: your name and email, suggested for git commits (saved per computer, never committed)
   - `setup/apt-packages.txt`, `setup/flatpaks.txt`, `setup/vscode-extensions.txt`, `setup/gnome-extensions.txt`: your apps
   - the apps in `crates/dot-core/src/apps.rs`: which outside apps to install (`entries`), and what each one adds (`APP_PARTS`, so `dot check` knows their packages). After changing them: `UPDATE_GENERATED=1 cargo test -p dot` writes the website's list (`site/apps.json`) again
   - the configs in `home/bash/`, `home/ghostty/`, `home/starship/` and so on, to taste. `home/claude/` holds my Claude Code instructions; delete it if you don't want them.
2. Give your fork its own release of the dot app (a new computer installs it first): push a `v3.*` tag, which builds its .deb, then pin it and push the pin. See [Its releases](maintenance.md#its-releases):

   ```bash
   git tag v3.1.0 && git push origin v3.1.0
   PIN_REPO=YOU/dotfiles bash scripts/pin-release.sh v3.1.0   # needs gh; writes dist/app.pin
   git add dist/app.pin && git commit -m "Pin the dot app v3.1.0" && git push
   ```

3. On a fresh Ubuntu, run the one command with your fork:

   ```bash
   DOTFILES_REPO=https://github.com/YOU/dotfiles.git bash <(wget -qO- https://raw.githubusercontent.com/YOU/dotfiles/main/bootstrap.sh)
   ```

4. On your current computer, run `dot push` to save your own desktop settings into `setup/`.

Notes aren't part of it: `dot install` looks for a private repo of yours called `obsidian-vault` and skips it if there's none.
