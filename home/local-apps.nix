{ pkgs, lib, ... }:
let
  glibcPath = "${pkgs.glibc}/lib/ld-linux-x86-64.so.2";
  rpath = lib.makeLibraryPath [
    pkgs.openssl
    pkgs.wayland
    pkgs.libxkbcommon
    pkgs.libGL
    pkgs.gcc.cc.lib
  ];

  # Keeps GitHub release binaries in ~/.bin up to date (sha256-checked,
  # versions in ~/.bin/.versions: name, release key, installed file's sha256).
  # Runs at login, daily, and on nx apps. Nothing is installed unchecked:
  # offline keeps what's there; a bad download fails the run.
  fetchApps = pkgs.writeShellApplication {
    name = "local-apps-fetch";
    runtimeInputs = with pkgs; [ curl jq patchelf coreutils util-linux networkmanager libnotify ];
    text = ''
      bin="$HOME/.bin" state="$HOME/.bin/.versions"
      mkdir -p "$bin"
      touch "$state"
      # one run at a time
      exec 9>"$bin/.lock"
      flock 9
      # set by a download that failed its checks (not by being offline)
      failed=0
      bad() {
        rm -f "$part"
        echo "$name: $1, not installed" >&2
        notify-send -a apps "$name not installed" "$1" 2>/dev/null || true
        failed=1
      }

      nm-online -q -t 60 || echo "network not up yet, trying anyway" >&2

      # the key stored for an app, if any
      have() { awk -v n="$1" '$1 == n { print $2 }' "$state"; }
      # the installed file's sha256 when it was put there
      sum() { awk -v n="$1" '$1 == n { print $3 }' "$state"; }
      sha() { sha256sum "$1" | cut -d' ' -f1; }
      forget() {
        { grep -v "^$1 " "$state" || true; } > "$state.new"
        mv "$state.new" "$state"
      }
      remember() {
        forget "$1"
        echo "$1 $2 $3" >> "$state"
      }

      # patched for a loader or libraries this system no longer uses
      # (they go once an upgrade's old generations are collected)
      stale() {
        local f=$1; shift
        # static binaries have no interpreter
        patchelf --print-interpreter "$f" >/dev/null 2>&1 || return 1
        [ "$(patchelf --print-interpreter "$f")" != ${glibcPath} ] && return 0
        [ "''${1:-}" = --set-rpath ] && [ "$(patchelf --print-rpath "$f")" != "$2" ] && return 0
        return 1
      }

      # app, owner/repo, asset name, patchelf options
      update() {
        local name=$1 repo=$2 asset=$3; shift 3
        local dest="$bin/$name" part="$bin/.$name.part" json url digest key damaged=""
        # changed since it was installed
        if [ -f "$dest" ] && [ -n "$(sum "$name")" ] && [ "$(sha "$dest")" != "$(sum "$name")" ]; then
          damaged=1
        fi
        # intact but pointing at old paths: patch it again, no download needed
        if [ -f "$dest" ] && [ -z "$damaged" ] && [ -n "$(have "$name")" ] && stale "$dest" "$@"; then
          cp "$dest" "$part"
          if patchelf --set-interpreter ${glibcPath} "$@" "$part" && ! stale "$part" "$@"; then
            sync "$part"
            mv "$part" "$dest"
            sync "$bin"
            remember "$name" "$(have "$name")" "$(sha "$dest")"
            echo "$name: patched for this system's current libraries"
          else
            rm -f "$part"
            echo "$name: couldn't patch it for the current libraries" >&2
            failed=1
          fi
        fi
        if ! json=$(curl -fsSL --retry 2 --connect-timeout 10 --max-time 30 \
            -H "Accept: application/vnd.github+json" \
            "https://api.github.com/repos/$repo/releases/latest" 2>/dev/null) \
            || ! jq -e '.tag_name and (.assets | type == "array")' >/dev/null 2>&1 <<<"$json"; then
          # offline, rate-limited, or a wifi login page: nothing to check a download against
          if [ -f "$dest" ] && [ -z "$damaged" ]; then
            echo "$name: can't check for updates, keeping it" >&2
          else
            echo "$name: can't reach GitHub to check it, trying again later" >&2
          fi
          return 0
        fi
        url=$(jq -r --arg a "$asset" '.assets[] | select(.name == $a) | .browser_download_url' <<<"$json")
        digest=$(jq -r --arg a "$asset" '.assets[] | select(.name == $a) | .digest // empty' <<<"$json")
        if [ -z "$url" ]; then
          echo "$name: the latest release has no $asset" >&2
          return 0
        fi
        if [[ $digest != sha256:* ]]; then
          bad "GitHub gave no sha256 for it"
          return 0
        fi
        key=$digest
        if [ -f "$dest" ] && [ "$(have "$name")" = "$key" ]; then
          # from before sums were kept
          [ -z "$(sum "$name")" ] && remember "$name" "$key" "$(sha "$dest")"
          [ -z "$damaged" ] && return 0
        fi

        # give up if stalled (under 1 kB/s for a minute)
        if ! curl -fsSL --retry 2 --connect-timeout 10 --speed-limit 1024 --speed-time 60 \
            "$url" -o "$part"; then
          rm -f "$part"
          echo "$name: couldn't download" >&2
          return 0
        fi
        if [ "sha256:$(sha "$part")" != "$digest" ]; then
          bad "the download doesn't match its sha256"
          return 0
        fi
        # must be an ELF binary
        if [ "$(head -c 4 "$part" | od -An -tx1 | tr -d ' \n')" != 7f454c46 ]; then
          bad "the download isn't a Linux program"
          return 0
        fi
        # static binaries have no interpreter and need no patching
        if patchelf --print-interpreter "$part" >/dev/null 2>&1; then
          if ! patchelf --set-interpreter ${glibcPath} "$@" "$part" ||
             [ "$(patchelf --print-interpreter "$part" 2>/dev/null)" != ${glibcPath} ]; then
            bad "couldn't patch it for NixOS"
            return 0
          fi
        fi
        chmod +x "$part"
        # on disk before it replaces the old one, so a crash can't leave half a file
        sync "$part"
        # an update, not a first install
        local was=""
        [ -f "$dest" ] && [ -n "$(have "$name")" ] && was=1
        # a running copy keeps going; the next start gets the new one
        mv "$part" "$dest"
        sync "$bin"
        remember "$name" "$key" "$(sha "$dest")"
        local tag
        tag=$(jq -r '.tag_name // empty' <<<"$json" 2>/dev/null || true)
        if [ -n "$damaged" ]; then
          echo "$name: the installed copy was damaged, downloaded it again"
          notify-send -a apps "$name repaired" "the installed copy was damaged, downloaded it again" 2>/dev/null || true
        elif [ -n "$was" ]; then
          echo "$name: updated''${tag:+ to $tag}"
          notify-send -a apps "$name updated" "''${tag:-new version}" 2>/dev/null || true
        else
          echo "$name: installed''${tag:+ $tag}"
        fi
      }

      update uwuplsplay ilovealienz/uwuplsplay uwuplsplay-linux
      update stremio-cliuwu ilovealienz/stremio-cliuwu stremio-cliuwu-linux-amd64
      update zipline-upload ilovealienz/my-zipline-uploader zipline-upload --set-rpath ${rpath}
      exit "$failed"
    '';
  };
in
{
  # nx apps: check for updates now
  nx.tools.apps = fetchApps;

  systemd.user.services.local-apps = {
    Unit.Description = "Download local app binaries into ~/.bin";
    Service = {
      Type = "oneshot";
      RemainAfterExit = true;
      ExecStart = lib.getExe fetchApps;
      TimeoutStartSec = "15min";
    };
    # at login, and on rebuilds that change the script
    Install.WantedBy = [ "default.target" ];
  };

  # daily check (separate: local-apps stays active after login)
  systemd.user.services.local-apps-update = {
    Unit.Description = "Check local app binaries for updates";
    Service = {
      Type = "oneshot";
      ExecStart = lib.getExe fetchApps;
      TimeoutStartSec = "15min";
    };
  };
  systemd.user.timers.local-apps-update = {
    Unit.Description = "Check local app binaries for updates daily";
    Timer = {
      OnCalendar = "daily";
      Persistent = true;
      RandomizedDelaySec = "1h";
    };
    Install.WantedBy = [ "timers.target" ];
  };

  # uwuplsplay file type and link handler
  home.activation.localApps = lib.hm.dag.entryAfter ["writeBoundary"] ''
    mkdir -p "$HOME/.local/share/applications" "$HOME/.local/share/mime/packages"
    cat > "$HOME/.local/share/applications/uwuplsplay.desktop" << EOF
[Desktop Entry]
Name=uwuplsplay
Exec=$HOME/.bin/uwuplsplay %u
MimeType=application/x-uwuplsplay;x-scheme-handler/uwupls;
Type=Application
NoDisplay=true
EOF
    cat > "$HOME/.local/share/mime/packages/uwuplsplay.xml" << 'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="application/x-uwuplsplay">
    <comment>uwuplsplay stream link</comment>
    <glob pattern="*.uwuplsplay"/>
  </mime-type>
</mime-info>
EOF
    ${pkgs.shared-mime-info}/bin/update-mime-database "$HOME/.local/share/mime" >/dev/null 2>&1 || true
    ${pkgs.xdg-utils}/bin/xdg-mime default uwuplsplay.desktop application/x-uwuplsplay || true
    ${pkgs.xdg-utils}/bin/xdg-mime default uwuplsplay.desktop x-scheme-handler/uwupls || true
    ${pkgs.desktop-file-utils}/bin/update-desktop-database "$HOME/.local/share/applications" >/dev/null 2>&1 || true
  '';
}
