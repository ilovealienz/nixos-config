# Window and group helpers, one Rust program (../pkgs/sway-helpers/src/):
#
#   group-drag   Super+Shift+drag moves a whole tab group
#   app-group    related apps open as one tab group (Super+Alt+g toggles)
#   group-end    a tab group of one becomes a plain window
#   master-stack new windows go into a master and stack, or dwindle as in
#                Hyprland (Super+Alt+p, placement.nix); Super+s/t to override;
#                Super+Ctrl+k makes the focused window master, Super+Ctrl+j
#                rotates them, Super+g groups a window with what's beside it
#                or splits a group up in the layout
#   tab-split    Super+Ctrl+g: a music player and chats side by side in
#                one tab of a group, or back out
#   attention    XWayland attention requests shown as a count in the title
#                (Super+u also marks them urgent)
#   steam-rpc    the Steam game running shown in Discord (Vesktop) under
#                Discord's own app for it
#
# Scripts: fullscreen-toggle (Super+f) and sway-cycle-group (Super+Tab,
# Super+g, Super+Shift+j/k).
{ pkgs, lib, ... }:
let
  # group -> app_ids or XWayland classes (any case)
  groups = {
    chat = [ "vesktop" "dev.vencord.Vesktop" "signal" "ferdium" "org.telegram.desktop" "TelegramDesktop" ];
    minecraft = [ "org.prismlauncher.PrismLauncher" "com.mojang.minecraft" ];
    # the manager and its VM windows
    vm = [ ".virt-manager-wrapped" "virt-manager" ];
  };

  # what tab-split puts the chat group beside
  music = [ "spotifast" "io.github.nolight132.sonora" "spotify" ];

  # Steam games Discord doesn't know: Steam id -> a Discord app made for it
  # (discord.com/developers, named after the game). The rest come from
  # Discord's game list, fetched by steam-rpc-games (nxupdate runs it);
  # games it has under another name than Steam's are matched by name.
  steamGames = {
    # "4691990" = "";  # A Weird Game About Sausage
  };

  # Discord's game list as "<steam id> <discord app id>" lines, and as
  # "<discord app id> <lowercased name>" for names only one game has
  steamRpcGames = pkgs.writeShellApplication {
    name = "steam-rpc-games";
    runtimeInputs = [ pkgs.coreutils pkgs.curl pkgs.jq ];
    text = ''
      dir="''${XDG_STATE_HOME:-$HOME/.local/state}/steam-rpc"
      out="$dir/discord-games" names="$dir/discord-names" all="$dir/detectable.tmp"
      mkdir -p "$dir"
      if curl -sfL --max-time 60 -o "$all" https://discord.com/api/v9/applications/detectable \
          && jq -r '[.[] | .id as $d | (.third_party_skus // [])[]
              | select(.distributor == "steam") | "\(.id) \($d)"] | unique | .[]' \
            "$all" > "$out.tmp" && [ -s "$out.tmp" ] \
          && jq -r '[.[] | {id, n: ((.name // "") | gsub("\\s+"; " ") | ltrimstr(" ") | rtrimstr(" ") | ascii_downcase)}
              | select(.n != "" and (.id | test("^[0-9]+$")))]
              | group_by(.n) | map(select(length == 1) | .[0]) | .[] | "\(.id) \(.n)"' \
            "$all" > "$names.tmp" && [ -s "$names.tmp" ]; then
        mv "$out.tmp" "$out"
        mv "$names.tmp" "$names"
        rm -f "$all"
        echo "steam-rpc: $(wc -l < "$out") Steam games Discord knows, $(wc -l < "$names") names"
      else
        rm -f "$out.tmp" "$names.tmp" "$all"
        echo "steam-rpc: couldn't fetch Discord's game list" >&2
        exit 1
      fi
    '';
  };

  # must match the title_format rule in sway.nix
  titleSuffix = " [XWayland]";

  swayHelpers = pkgs.rustPlatform.buildRustPackage {
    pname = "sway-helpers";
    version = "1.9.0";
    src = ../pkgs/sway-helpers;
    cargoLock.lockFile = ../pkgs/sway-helpers/Cargo.lock;   # no dependencies
  };

  # each toggle flips a flag file
  toggle = name: flag: on: off: title: pkgs.writeShellApplication {
    inherit name;
    runtimeInputs = [ pkgs.coreutils pkgs.libnotify ];
    text = ''
      flag="''${XDG_STATE_HOME:-$HOME/.local/state}/${flag}"
      mkdir -p "$(dirname "$flag")"
      if [ -e "$flag" ]; then
        rm "$flag"; state="${off}"
      else
        touch "$flag"; state="${on}"
      fi
      notify-send -c osd -h string:x-canonical-private-synchronous:osd \
        -t 1500 "${title}" "$state"
    '';
  };
  groupToggle = toggle "app-group-toggle" "app-group/off" "off" "on" "app grouping";
  urgentToggle = toggle "attention-urgent-toggle" "xwayland-attention/urgent" "on" "off" "xwayland urgent";

  # ── Super+f: Proton games are floated first (they revert fullscreen tiled) ──
  # The _fs_float mark keeps master-stack from moving them while floated.
  fsToggle = pkgs.writeShellApplication {
    name = "fullscreen-toggle";
    runtimeInputs = [ pkgs.jq pkgs.sway ];
    text = ''
      read -r id fs class border width < <(swaymsg -t get_tree | jq -r '
        first(.. | objects | select(.focused == true))
        | "\(.id) \(.fullscreen_mode) \(.window_properties.class // "-") \(.border) \(.current_border_width)"')

      case "$class" in
        steam_app_*|steam_proton) ;;
        *) swaymsg -q fullscreen toggle; exit 0 ;;
      esac

      if [ "$fs" != 0 ]; then
        # one step at a time: Wine drops changes mid-transition
        swaymsg -q "[con_id=$id] fullscreen disable"
        sleep 0.2
        swaymsg -q "[con_id=$id] floating disable"
        sleep 0.2
        # a border change resends the size
        [ "$border" = none ] && other=pixel || other=none
        case "$border" in normal|pixel) restore="$border $width" ;; *) restore=$border ;; esac
        swaymsg -q "[con_id=$id] border $other"
        swaymsg -q "[con_id=$id] border $restore"
        swaymsg -q "[con_id=$id] unmark _fs_float"
      else
        swaymsg -q "[con_id=$id] mark --add _fs_float, floating enable"
        sleep 0.2   # let the game settle at its own size first
        swaymsg -q "[con_id=$id] fullscreen enable"
      fi
    '';
  };

  # ── cycle tabs in the current tabbed/stacked group, wrapping around ──
  cycleGroup = pkgs.writeShellApplication {
    name = "sway-cycle-group";
    runtimeInputs = [ pkgs.jq pkgs.sway ];
    excludeShellChecks = [ "SC2016" ];
    text = ''
      case "''${1:-}" in
        # ── Super+g: group with what's beside it, or split a group up ──
        group)
          exec ${swayHelpers}/bin/sway-helpers group ;;
        # ── group-aware move ──
        up|down)
          IFS=$'\t' read -r plo gplo < <(swaymsg -t get_tree | jq -r '
            . as $r
            | (first(paths(type == "object" and .focused == true and .type == "con")) // empty) as $p
            | select($p[-2] == "nodes")
            | (if ($p | length) >= 4 then ($r | getpath($p[:-4])).layout else "none" end) as $gplo
            | [($r | getpath($p[:-2])).layout, $gplo] | @tsv') || exit 0
          if [[ ($plo == tabbed || $plo == stacked) && $gplo != splitv ]]; then
            swaymsg -q "focus parent; splitv; focus child; move $1"
          else
            swaymsg -q "move $1"
          fi
          exit 0 ;;
      esac

      # ── Super+Tab: cycle tabs in the current group, wrapping ──
      dir=''${1:-1}
      id=$(swaymsg -t get_tree | jq -r --argjson d "$dir" '
        [.. | objects
          | select(.layout == "tabbed" or .layout == "stacked")
          | select([.nodes[] | .. | objects | select(.focused == true)] | length > 0)
        ] | last // empty
        | .nodes as $n
        | ($n | length) as $len
        | ($n | map([.. | objects | .focused] | any) | index(true)) as $i
        | $n[((($i + $d) % $len) + $len) % $len].id')
      if [ -n "$id" ]; then
        swaymsg -q "[con_id=$id] focus"
      fi
    '';
  };

  args = lib.concatMap
    (name: [ "--group" "${name}=${lib.concatStringsSep "," groups.${name}}" ])
    (lib.attrNames groups)
    ++ [ "--title-suffix" titleSuffix ]
    ++ lib.concatMap (s: [ "--steam-game" "${s}=${steamGames.${s}}" ])
      (lib.filter (s: steamGames.${s} != "") (lib.attrNames steamGames));
in
{
  systemd.user.services.sway-helpers = {
    Unit = {
      Description = "Tab group dragging, app grouping, ending groups of one, master stack and dwindle layouts, XWayland attention and Steam games in Discord for sway";
      After = [ "sway-session.target" ];
      PartOf = [ "sway-session.target" ];
    };
    Service = {
      ExecStart = "${swayHelpers}/bin/sway-helpers ${lib.escapeShellArgs args}";
      Restart = "on-failure";
      RestartSec = 3;
    };
    Install.WantedBy = [ "sway-session.target" ];
  };

  nx.tools.steam-rpc-games = steamRpcGames;

  # the game list on the first rebuild; nxupdate refreshes it
  home.activation.steamRpcGames = lib.hm.dag.entryAfter [ "writeBoundary" ] ''
    rpcDir="''${XDG_STATE_HOME:-$HOME/.local/state}/steam-rpc"
    if [ ! -s "$rpcDir/discord-games" ] || [ ! -s "$rpcDir/discord-names" ]; then
      run ${lib.getExe steamRpcGames} || true
    fi
  '';

  wayland.windowManager.sway.config.keybindings = {
    "Mod4+Alt+g" = "exec ${lib.getExe groupToggle}";
    "Mod4+Control+k" = "exec ${swayHelpers}/bin/sway-helpers master";
    "Mod4+Control+j" = "exec ${swayHelpers}/bin/sway-helpers rotate";
    "Mod4+Control+g" = "exec ${swayHelpers}/bin/sway-helpers tab-split ${lib.escapeShellArgs [
      "--group" "chat=${lib.concatStringsSep "," groups.chat}"
      "--music" (lib.concatStringsSep "," music)
    ]}";
    "Mod4+u" = "exec ${lib.getExe urgentToggle}";

    "Mod4+f" = "exec ${lib.getExe fsToggle}";
    "Mod4+g" = "exec ${lib.getExe cycleGroup} group";
    "Mod4+Tab" = "exec ${lib.getExe cycleGroup} 1";
    "Mod4+Shift+k" = "exec ${lib.getExe cycleGroup} up";
    "Mod4+Shift+j" = "exec ${lib.getExe cycleGroup} down";
  };

  # group-drag: Super and Shift in either order
  wayland.windowManager.sway.extraConfig = ''
    bindsym --no-repeat Mod4+Shift_L nop group-drag
    bindsym --no-repeat Mod4+Shift_R nop group-drag
    bindsym --no-repeat Shift+Super_L nop group-drag
    bindsym --no-repeat Shift+Super_R nop group-drag
    bindsym --release Mod4+Shift_L nop group-drag-off
    bindsym --release Mod4+Shift_R nop group-drag-off
    bindsym --release Shift+Super_L nop group-drag-off
    bindsym --release Shift+Super_R nop group-drag-off
  '';
}
