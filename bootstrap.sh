#!/usr/bin/env bash
# nixos-config bootstrap
# usage: chmod +x bootstrap.sh && sudo ./bootstrap.sh
#    or: curl -fsSL <url> | sudo bash
set -uo pipefail

REPO="https://github.com/ilovealienz/nixos-config"
NIXOS_DIR="/etc/nixos"
USER_NAME="pc"
# what install says and the build's output, kept for after a failed build
LOG="/var/log/nixos-bootstrap.log"
# installed from Flathub on a new machine (more later: flatpak install
# flathub <id>)
FLATPAKS=(org.vinegarhq.Sober com.usebottles.bottles io.github.kolunmi.Bazaar dev.vencord.Vesktop
  io.gitlab.librewolf-community com.brave.Browser org.prismlauncher.PrismLauncher com.protonvpn.www
  net.davidotek.pupgui2)
# not on Flathub: the latest .flatpak from its GitHub releases
PHOTOCRAFT_REPO=storytold/photocraft
# not on Flathub: its own repo, so flatpak update keeps it current
SONORA_REF=https://sonorahq.github.io/sonora/sonora.flatpakref

# flakes are off on a fresh install
export NIX_CONFIG="experimental-features = nix-command flakes"

B=$'\e[1m'; R=$'\e[31m'; G=$'\e[32m'; Y=$'\e[33m'; C=$'\e[36m'; X=$'\e[0m'
log()  { { echo "$*" >> "$LOG"; } 2>/dev/null; }
say()  { echo "${C}==>${X} $*"; log "==> $*"; }
ok()   { echo "${G} ok${X} $*"; log " ok $*"; }
warn() { echo "${Y} !!${X} $*"; log " !! $*"; }
err()  { echo "${R}!!!${X} $*"; log "!!! $*"; }

[ "$EUID" -ne 0 ] && { err "run it with sudo"; exit 1; }

# ─────────────────────────────────────────────────────────────────────
# install
# ─────────────────────────────────────────────────────────────────────
# git as root on the pc-owned checkout (from nixpkgs until the first build)
rgit() {
  if command -v git >/dev/null; then
    git -c safe.directory="$NIXOS_DIR" -C "$NIXOS_DIR" "$@"
  else
    nix-shell -p git --run "git -c safe.directory=$(printf %q "$NIXOS_DIR") -C $(printf %q "$NIXOS_DIR") $(printf '%q ' "$@")"
  fi
}

# every file staged, so the flake sees them, and the generic host's
# hardware config too (git-ignored, never committed)
stage() {
  rgit add -A 2>/dev/null || true
  rgit add -f hosts/generic/hardware-configuration.nix 2>/dev/null || true
}

# online, and GitHub and the Nix cache reachable (no curl on a fresh install)
online() {
  local h
  for h in github.com cache.nixos.org; do
    if ! timeout 5 bash -c ": </dev/tcp/$h/443" 2>/dev/null; then
      err "can't reach $h: check the network (nmtui), then try again"
      return 1
    fi
  done
}

# what the config needs from the machine: NixOS on x86_64, booted with UEFI
# (systemd-boot), the EFI partition mounted at /boot; warns about space
preflight() {
  local free
  [ -e /etc/NIXOS ] || { err "this isn't NixOS: install NixOS first, then run this"; return 1; }
  if mountpoint -q /iso 2>/dev/null; then
    err "this is the NixOS installer: install NixOS to the disk first, boot it, then run this"
    return 1
  fi
  [ "$(uname -m)" = x86_64 ] || { err "the config is for x86_64, this is $(uname -m)"; return 1; }
  if [ ! -d /sys/firmware/efi ]; then
    err "booted in legacy BIOS mode: the config uses systemd-boot, which needs UEFI"
    echo "   turn on UEFI (and off CSM/legacy) in the firmware, reinstall NixOS booted that way"
    return 1
  fi
  if [ "$(findmnt -n -o FSTYPE /boot 2>/dev/null)" != vfat ]; then
    err "/boot isn't the EFI partition (FAT): systemd-boot installs there"
    echo "   mount the EFI system partition at /boot (and in hardware-configuration.nix)"
    return 1
  fi
  ok "NixOS, x86_64, UEFI, EFI partition at /boot"
  # a kernel and initrd per generation (up to 10 kept)
  free=$(df --output=avail -BM /boot | tail -n1 | tr -dc 0-9)
  [ "${free:-0}" -lt 200 ] && warn "only ${free}MB free on /boot: the build may fail to install the boot entries"
  # the first build downloads a lot
  free=$(df --output=avail -BG /nix | tail -n1 | tr -dc 0-9)
  [ "${free:-0}" -lt 20 ] && warn "only ${free}GB free for /nix: the first build needs around 20GB"
  # NixOS's boot loader isn't signed
  if [ "$(od -An -t u1 -j4 -N1 /sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-e8c13b6e5bcd 2>/dev/null | tr -d ' ')" = 1 ]; then
    warn "Secure Boot is on: turn it off in the firmware, or NixOS won't start"
  fi
  return 0
}

install() {
  log ""
  log "──── install $(date '+%F %T') ────"
  preflight || return 1
  online || return 1

  # an existing checkout: carry on with it (after a failed build), or start
  # again from GitHub
  local fresh=1
  if [ -d "$NIXOS_DIR/.git" ]; then
    warn "$NIXOS_DIR is already a git repo"
    echo "   c) carry on with it        (pick the host and build)"
    echo "   r) re-clone from GitHub    (moves it aside: uncommitted changes go with it)"
    read -rp "   [c/r, anything else cancels] " a
    case "$a" in
      c|C) fresh=0 ;;
      r|R) ;;
      *) return 0 ;;
    esac
  fi

  # warn if the account this config manages isn't the one you're using
  if [ "${SUDO_USER:-root}" != "$USER_NAME" ] && [ "${SUDO_USER:-root}" != "root" ]; then
    echo
    warn "you're '${SUDO_USER}', but this config manages '${USER_NAME}'"
    echo "   nothing gets deleted — you'll just have two accounts."
    echo "   log in as '${USER_NAME}' afterwards; '${SUDO_USER}' stays as a fallback."
    read -rp "   continue? [y/N] " a
    [[ "$a" =~ ^[Yy]$ ]] || return 0
  fi

  if [ "$fresh" = 1 ]; then
    say "cloning config..."
    local backup
    backup="/etc/nixos-backup-$(date +%s)"
    nix-shell -p git --run "bash -s" <<EOF || { err "clone failed"; return 1; }
set -euo pipefail
shopt -s dotglob
tmp=\$(mktemp -d)
git clone '$REPO' "\$tmp/repo"
mkdir -p '$backup'
mv '$NIXOS_DIR'/* '$backup'/ 2>/dev/null || true
mv "\$tmp"/repo/* '$NIXOS_DIR'/
rm -rf "\$tmp"
git config --global --add safe.directory '$NIXOS_DIR'
EOF
    ok "cloned (old config backed up to $backup)"
  fi

  # what's about to be built, and any changes not committed
  echo
  say "config at: $(rgit log -1 --format='%h %s (%cr)' 2>/dev/null)"
  local changed
  # (not the generic host's hardware config or local theme: staged, never committed)
  changed=$(rgit status --porcelain 2>/dev/null | grep -vcE '(hosts/generic/hardware-configuration\.nix|local-theme\.json)$')
  [ "$changed" -gt 0 ] && echo "   plus uncommitted changes (files: $changed)"

  # pick a host from what's actually in the repo
  local hosts=()
  mapfile -t hosts < <(find "$NIXOS_DIR/hosts" -mindepth 1 -maxdepth 1 -type d -printf '%f\n' 2>/dev/null | sort)
  [ ${#hosts[@]} -eq 0 ] && { err "no host folders in $NIXOS_DIR/hosts"; return 1; }
  echo
  say "which machine is this?"
  local HOST
  select HOST in "${hosts[@]}"; do [ -n "${HOST:-}" ] && break; done
  # no input left
  [ -n "${HOST:-}" ] || return 1

  say "generating hardware config..."
  nixos-generate-config --show-hardware-config > "$NIXOS_DIR/hosts/$HOST/hardware-configuration.nix"

  say "staging files (untracked files are invisible to the flake)..."
  chown -R "$USER_NAME":users "$NIXOS_DIR" 2>/dev/null || true
  stage

  read -rp "   build #$HOST from this? [Y/n] " a
  [[ "$a" =~ ^[Nn] ]] && return 0

  say "building #$HOST (first build takes a while; output also in $LOG)..."
  # through script, so nix still sees a terminal (its progress bar, not
  # every build's output) and the log gets a copy
  if ! script -qefa -c "nixos-rebuild switch --flake '$NIXOS_DIR#$HOST'" "$LOG"; then
    err "build or switch failed: see $LOG (less -R shows it with colours)"
    echo "   fix it, then 1) install again and choose c) to carry on"
    return 1
  fi
  ok "built and switched"

  # the installer's channels: unused with flakes, and NixOS warns about them
  rm -rf /root/.nix-defexpr/channels /nix/var/nix/profiles/per-user/root/channels \
    /nix/var/nix/profiles/per-user/root/channels-*-link
  export NIX_PATH=nixpkgs=flake:nixpkgs

  # users created by nix have no password — set one or you can't log in
  echo
  say "set a password for '$USER_NAME'"
  local s
  until passwd "$USER_NAME"; do
    read -rp "   try again? [Y/n] " s || s=n
    [[ "$s" =~ ^[Nn] ]] && { warn "skipped: set it before logging out (repair → 1)"; break; }
  done

  say "creating xdg user directories..."
  sudo -u "$USER_NAME" xdg-user-dirs-update 2>/dev/null || true

  # the weather key and birthday list, from the repo's encrypted copy
  if [ -f "$NIXOS_DIR/secrets.age" ]; then
    echo
    say "put the weather key and birthdays in place? (passphrase in Bitwarden)"
    read -rp "   [Y/n] " s
    if [[ ! "$s" =~ ^[Nn] ]]; then
      until sudo -u "$USER_NAME" -i nx secrets unpack; do
        read -rp "   try again? [Y/n] " s || s=n
        [[ "$s" =~ ^[Nn] ]] && { warn "skipped: nx secrets unpack later"; break; }
      done
    fi
  fi

  echo
  say "add Flathub and install ${FLATPAKS[*]}, then Sonora and Photocraft?"
  read -rp "   [Y/n] " s
  if [[ "$s" =~ ^[Nn] ]]; then
    warn "skipped: 3) flatpaks in the menu later"
  else
    flatpaks
  fi

  echo
  say "set up pushing to GitHub from this machine? (nxpush)"
  read -rp "   [Y/n] " s
  if [[ "$s" =~ ^[Nn] ]]; then
    warn "skipped: repair → 5 later"
  else
    github_push
  fi

  notes
}

# ─────────────────────────────────────────────────────────────────────
# pushing to GitHub (nxpush): an SSH key and an SSH remote
# ─────────────────────────────────────────────────────────────────────
github_push() {
  local home key out s git=/run/current-system/sw/bin/git
  home=$(getent passwd "$USER_NAME" | cut -d: -f6)
  if [ -z "$home" ] || [ ! -d "$home" ]; then
    err "no home directory for '$USER_NAME'"
    return 1
  fi
  key="$home/.ssh/id_ed25519"
  if [ -f "$key" ]; then
    ok "using the key already there ($key)"
  else
    sudo -u "$USER_NAME" mkdir -p -m 700 "$home/.ssh"
    say "making a key (a passphrase is optional; with one, nxpush asks for it)"
    sudo -u "$USER_NAME" ssh-keygen -t ed25519 -C "$USER_NAME@$(hostname)" -f "$key" \
      || { err "no key made"; return 1; }
  fi
  "$git" -c safe.directory="$NIXOS_DIR" -C "$NIXOS_DIR" remote set-url origin "git@github.com:ilovealienz/nixos-config.git" \
    || { err "couldn't switch the repo to SSH"; return 1; }
  echo
  echo " add this key on GitHub: Settings → SSH and GPG keys → New SSH key"
  echo
  cat "$key.pub"
  echo
  # success still exits 1 (no shell)
  while :; do
    # Ctrl+D skips
    read -rp " press enter once it's added (s to skip) " s || s=s
    if [[ "$s" =~ ^[Ss] ]]; then
      warn "skipped: nxpush won't work until the key is on GitHub (repair → 5)"
      return 0
    fi
    out=$(sudo -u "$USER_NAME" ssh -i "$key" -o StrictHostKeyChecking=yes -T git@github.com 2>&1 || true)
    if [[ "$out" == *"successfully authenticated"* ]]; then
      ok "GitHub accepts this machine's key: nxpush works"
      return 0
    fi
    warn "not accepted yet: ${out:0:120}"
  done
}

# ─────────────────────────────────────────────────────────────────────
# Flathub and the flatpaks above (needs the network)
# ─────────────────────────────────────────────────────────────────────
flatpaks() {
  local fp=/run/current-system/sw/bin/flatpak
  if [ ! -x "$fp" ]; then
    err "flatpak isn't installed yet: run the install first"
    return 1
  fi
  if ! "$fp" remote-add --system --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo; then
    err "couldn't add Flathub (offline?)"
    return 1
  fi
  ok "Flathub added"
  if "$fp" install --system --noninteractive flathub "${FLATPAKS[@]}"; then
    ok "installed ${FLATPAKS[*]}"
  else
    err "not all installed: 3) flatpaks in the menu to try again"
  fi
  if "$fp" install --system --noninteractive --or-update --from "$SONORA_REF"; then
    ok "installed Sonora"
  else
    err "Sonora didn't install: 3) flatpaks in the menu to try again"
  fi
  # less than they ask for: Sonora reads the music folder, not everything;
  # ProtonUp-Qt can't edit shell startup files or run commands outside its sandbox
  "$fp" override --system --nofilesystem=host --filesystem=xdg-music:ro io.github.nolight132.sonora
  "$fp" override --system --nofilesystem='~/.zshrc' --nofilesystem='~/.bashrc' --nofilesystem='~/.kshrc' \
    --nofilesystem='~/.config/fish/fish_variables' --no-talk-name=org.freedesktop.Flatpak net.davidotek.pupgui2
  photocraft
}

# Photocraft's latest x86_64 .flatpak; run again, it updates it (flatpak
# update doesn't)
photocraft() {
  local fp=/run/current-system/sw/bin/flatpak curl=/run/current-system/sw/bin/curl url tmp
  url=$("$curl" -sfL "https://api.github.com/repos/$PHOTOCRAFT_REPO/releases/latest" \
    | grep -o '"browser_download_url": *"[^"]*-linux-x86_64\.flatpak"' | head -n1 | cut -d'"' -f4)
  if [ -z "$url" ]; then
    warn "couldn't find Photocraft's latest .flatpak: 3) flatpaks in the menu to try again"
    return 1
  fi
  tmp=$(mktemp --suffix=.flatpak)
  if "$curl" -fL --retry 2 -o "$tmp" "$url" \
      && "$fp" install --system --noninteractive --reinstall --bundle "$tmp"; then
    ok "installed Photocraft ($(basename "$url"))"
  else
    err "Photocraft didn't install: 3) flatpaks in the menu to try again"
  fi
  rm -f "$tmp"
}

# ─────────────────────────────────────────────────────────────────────
# repair
# ─────────────────────────────────────────────────────────────────────
repair() {
  cat <<MENU

${B}repair${X}
  1) set the '$USER_NAME' password             ${Y}(can't log in)${X}
  2) reset home-manager profile        ${Y}(theming/config not applying)${X}
  3) fix ownership + stage files       ${Y}("not tracked by Git" errors)${X}
  4) roll back to previous generation  ${Y}(rebuild broke the system)${X}
  5) set up pushing to GitHub          ${Y}(nxpush can't push)${X}
  b) back
MENU
  read -rp "> " c || return
  case "$c" in
    1)
      id "$USER_NAME" >/dev/null 2>&1 || { err "'$USER_NAME' doesn't exist yet"; return; }
      passwd "$USER_NAME"
      ;;
    2)
      echo
      echo " symptoms: gtk/qt theming not applying · waybar, mako or kitty on"
      echo " defaults · wrong mime handlers · autostarts not running ·"
      echo " 'syntax error, unexpected end of file' from env-manifest.nix ·"
      echo " home-manager-$USER_NAME.service failed"
      echo
      echo " cause: the user profile manifest gets corrupted, so home-manager"
      echo " can't install over it and activation dies part-way — silently."
      echo " nothing of yours lives there; it's rebuilt from your config."
      echo
      local h; h=$(getent passwd "$USER_NAME" | cut -d: -f6)
      if [ -z "$h" ] || [ "$h" = "/" ] || [ ! -d "$h" ]; then
        err "no home directory for '$USER_NAME' — refusing to delete anything"
        return
      fi
      read -rp " reset it? [y/N] " a
      [[ "$a" =~ ^[Yy]$ ]] || return
      rm -f  "$h/.nix-profile"
      rm -rf "$h/.local/state/nix/profiles/profile"*
      rm -rf "$h/.local/state/home-manager"
      ok "cleared — rebuild to recreate it (nxrebuild)"
      ;;
    3)
      chown -R "$USER_NAME":users "$NIXOS_DIR" 2>/dev/null || true
      stage
      ok "ownership set to $USER_NAME, all files staged"
      ;;
    4)
      nixos-rebuild list-generations 2>/dev/null | head -6 | sed 's/^/   /'
      read -rp " roll back to the previous generation? [y/N] " a
      [[ "$a" =~ ^[Yy]$ ]] && nixos-rebuild switch --rollback && ok "rolled back"
      ;;
    5) github_push ;;
    b|B) return ;;
    *) echo "?" ;;
  esac
}

# ─────────────────────────────────────────────────────────────────────
notes() {
  cat <<NOTE

${B}────────────────────────────────────────────${X}
${B} not handled by the config${X}
${B}────────────────────────────────────────────${X}

 ${C}weather key, birthdays${X}   kept encrypted in the repo (secrets.age)
     nx secrets unpack         passphrase in Bitwarden, asked once
   not set up yet: put them in place, then nx secrets init (once)
   a new openweathermap key: put it in place, then nxpush packs it
     mkdir -p ~/.config/weather
     echo "YOUR_KEY" > ~/.config/weather/key
     chmod 600 ~/.config/weather/key
   (new keys take up to 2h to activate)

 ${C}flatpaks${X}   Flathub is added during install (or 3 in the menu)
     flatpak install flathub <app id>
   Photocraft isn't on Flathub: 3 in the menu installs or updates it

 ${C}installed as generic${X}   make this machine a host of its own
     nx host <name>            after arranging the screens (nx display)

 ${C}check your displays${X}   modes are hardcoded per host
     swaymsg -t get_outputs
   fix hosts/<host>/monitors.nix if they don't match

 ${C}install log${X}   $LOG

 log out and back in. from now on: ${B}nxrebuild${X}

NOTE
}

# ─────────────────────────────────────────────────────────────────────
main() {
  while true; do
    cat <<MENU

${B}nixos-config${X}   $(hostname)

  1) install       ${Y}(fresh machine, or carry on after a failed build)${X}
  2) repair
  3) flatpaks      ${Y}(Flathub apps, browsers, Vesktop, Prism, Sonora, Photocraft)${X}
  4) post-install notes
  q) quit
MENU
    read -rp "> " c || exit 1   # no input left
    case "$c" in
      1) install ;;
      2) repair ;;
      3) flatpaks ;;
      4) notes ;;
      q|Q) exit 0 ;;
      *) echo "?" ;;
    esac
    echo; read -rp "press enter..." || exit 1
  done
}

# piped in (curl ... | sudo bash) the script is stdin, so answers come from
# the terminal instead
if [ -t 0 ]; then
  main
elif (: </dev/tty) 2>/dev/null; then
  main </dev/tty
else
  err "no terminal to answer on: download it and run sudo ./bootstrap.sh"
  exit 1
fi
