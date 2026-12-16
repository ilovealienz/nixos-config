# App -> workspace placement and the window layout (sway-helpers.nix),
# chosen together from the layout menu (Super+Alt+p, or the bar's layout
# symbol). Placement rules match the whole name, any case.
# App ids: swaymsg -t get_tree | grep -E 'app_id|class'
{ config, pkgs, lib, osConfig, ... }:
let
  c = osConfig.theme.colors;

  placementRules = {
    "1" = [ { app_id = "firefox"; } { app_id = "brave-browser"; } { class = "Brave-browser"; } { app_id = "librewolf"; } { app_id = "LibreWolf"; } { app_id = "io.gitlab.librewolf-community"; } ];
    "2" = [ { app_id = "io.github.nolight132.sonora"; } { app_id = "spotifast"; } { app_id = "spotify"; } { class = "Spotify"; } { app_id = "signal"; } { app_id = "vesktop"; } { app_id = "dev.vencord.Vesktop"; } ];
    "3" = [ { app_id = "mpv"; } ];
    "4" = [ { app_id = "kitty"; } { app_id = "foot"; } ];
    # Thunar's main window only, so its dialogs stay where you are
    "5" = [ { app_id = "yazi"; } { app_id = "thunar"; title = ".* - Thunar"; } ];
    "6" = [ { app_id = "org.qbittorrent.qBittorrent"; } ];
    # NixOS's virt-manager reports its wrapper's name
    "7" = [ { app_id = "virt-manager"; } { app_id = ".virt-manager-wrapped"; } ];
  };
  placementConf = lib.concatStrings (lib.flatten (lib.mapAttrsToList (ws: rules:
    map (r: "assign [${lib.concatStringsSep " "
      (lib.mapAttrsToList (k: v: "${k}=\"(?i)^${v}$\"") r)}] workspace number ${ws}\n") rules)
    placementRules));

  # the bar shows each as a dwm-style symbol
  layoutMenu = pkgs.writeShellApplication {
    name = "layout-menu";
    runtimeInputs = [ pkgs.coreutils pkgs.sway pkgs.fuzzel pkgs.libnotify pkgs.procps ];
    text = ''
      link="$HOME/.local/state/sway/placement.conf"
      cfg="$HOME/.config/sway"
      flag="''${XDG_STATE_HOME:-$HOME/.local/state}/master-stack/dwindle"
      names=("master stack" "dwindle" "master stack no placement" "dwindle no placement")
      # dwindle is [\] on the bar (escaped once more for the JSON)
      symbols=("[]=" "[\\\\]" "[]-" "[\\\\]-")

      cur=0
      [ -e "$flag" ] && cur=1
      [ "$(readlink "$link" || true)" = "$cfg/placement-off.conf" ] && cur=$((cur + 2))

      if [ "''${1:-}" = status ]; then
        printf '{"text":"%s","tooltip":"%s"}\n' "''${symbols[$cur]}" "''${names[$cur]}"
        exit 0
      fi

      rows=()
      for i in "''${!names[@]}"; do
        if [ "$i" = "$cur" ]; then rows+=("● ''${names[$i]}"); else rows+=("  ''${names[$i]}"); fi
      done
      i=$(printf '%s\n' "''${rows[@]}" | fuzzel --dmenu --index --prompt 'layout: ' \
            --lines "''${#rows[@]}" --width 38) || exit 0
      [[ $i =~ ^[0-3]$ ]] && [ "$i" != "$cur" ] || exit 0

      mkdir -p "$(dirname "$flag")" "$(dirname "$link")"
      if (( i % 2 )); then touch "$flag"; else rm -f "$flag"; fi
      place=on
      (( i >= 2 )) && place=off
      if [ "$(readlink "$link" || true)" != "$cfg/placement-$place.conf" ]; then
        ln -sfn "$cfg/placement-$place.conf" "$link"
        # restarts waybar too, which reads the new symbol
        swaymsg -q reload
      else
        pkill -RTMIN+13 waybar || true
      fi
      notify-send -c osd -h string:x-canonical-private-synchronous:osd \
        -t 1500 "layout" "''${names[$i]}"
    '';
  };

  # switch to a workspace only while placement is on
  placementFollow = pkgs.writeShellApplication {
    name = "placement-follow";
    runtimeInputs = [ pkgs.coreutils pkgs.sway ];
    text = ''
      [ "$(readlink "$HOME/.local/state/sway/placement.conf" || true)" = "$HOME/.config/sway/placement-off.conf" ] && exit 0
      swaymsg -q "workspace number $1"
    '';
  };
in
{
  options.my.placementFollow = lib.mkOption {
    type = lib.types.package;
    readOnly = true;
    description = "switches to a workspace only while placement is on";
  };

  config = {
    my.placementFollow = placementFollow;

    xdg.configFile."sway/placement-on.conf".text = placementConf;
    xdg.configFile."sway/placement-off.conf".text = "# window placement off\n";
    # on by default; the menu's choice persists
    home.activation.swayPlacement = lib.hm.dag.entryAfter [ "linkGeneration" ] ''
      mkdir -p "$HOME/.local/state/sway"
      # the old "master stack focused" layout, now dwindle
      rm -f "''${XDG_STATE_HOME:-$HOME/.local/state}/master-stack/focused"
      if [ ! -L "$HOME/.local/state/sway/placement.conf" ]; then
        ln -sfn "$HOME/.config/sway/placement-on.conf" "$HOME/.local/state/sway/placement.conf"
      fi
    '';

    home.packages = [ layoutMenu ];
    wayland.windowManager.sway.config.keybindings."Mod4+Alt+p" = "exec ${lib.getExe layoutMenu}";

    wayland.windowManager.sway.extraConfig = ''
      # app -> workspace rules, turned off from the layout menu
      include $HOME/.local/state/sway/placement.conf
    '';

    # placed on the bar (before the bell) in waybar.nix
    programs.waybar.settings.mainBar."custom/layout" = {
      return-type = "json";
      exec = "${lib.getExe layoutMenu} status";
      # refreshed by the menu (or by sway's reload restarting waybar)
      signal = 13;
      on-click = lib.getExe layoutMenu;
      exec-on-event = false;
    };
    programs.waybar.style = ''
      #custom-layout {
        padding: 0 3px;
        color: #${c.fg};
      }
      #custom-layout:hover {
        color: #${c.accent};
      }
    '';
  };
}
