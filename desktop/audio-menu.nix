# Super+Shift+A: audio menu, outputs and mics as rows (audio-ui from msqu, in a
# kitty panel). Arrows move, Enter switches (current mic: mute), r renames,
# h hides, x resets a name. Settings in ~/.config/uwuaudio.
{ config, pkgs, lib, osConfig, ... }:
let
  colours = pkgs.writeText "audio-ui.conf"
    (lib.concatStrings (lib.mapAttrsToList (n: v: "color ${n} ${v}\n") osConfig.theme.colors));

  loop = pkgs.writeShellApplication {
    name = "audio-menu-loop";
    runtimeInputs = [ config.my.msquUi pkgs.pulseaudio pkgs.jq pkgs.coreutils pkgs.gnugrep pkgs.gawk pkgs.libnotify ];
    text = ''
      cfg="''${XDG_CONFIG_HOME:-$HOME/.config}/uwuaudio"
      hidden="$cfg/hidden" names="$cfg/names"
      mkdir -p "$cfg"; touch "$hidden"

      # names file: "device.name = Nickname"
      nickname() {
        [ -f "$names" ] || return 0
        awk -v k="$1" '{ i = index($0, "="); n = substr($0, 1, i - 1); v = substr($0, i + 1)
          gsub(/^ +| +$/, "", n); gsub(/^ +| +$/, "", v)
          if (i && n == k) { print v; exit } }' "$names"
      }
      drop_nickname() {
        touch "$names"
        awk -v k="$1" '{ i = index($0, "="); n = substr($0, 1, i - 1)
          gsub(/^ +| +$/, "", n); if (!i || n != k) print }' "$names" > "$names.tmp"
        mv "$names.tmp" "$names"
      }
      label() {
        local n
        n=$(nickname "$1")
        printf '%s' "''${n:-$2}" | tr '\t\n' '  '
      }
      valid() { [[ $1 =~ ^[0-9]+$ ]] && (( $1 < $2 )); }
      ui() { audio-ui --config ${colours} --frame "$@"; }

      last=""   # the device acted on, selected again (not after switching output)
      while :; do
        if ! sink=$(pactl get-default-sink); then
          notify-send -a audio "audio menu" "can't reach PipeWire"
          exit 1
        fi
        source=$(pactl get-default-source)
        sinks=$(pactl -f json list sinks)
        sources=$(pactl -f json list sources \
          | jq 'map(select(.name | endswith(".monitor") | not))')
        desc() { jq -r --arg n "$2" '.[] | select(.name == $n) | .description // .name' <<< "$1"; }
        muted=$(jq -r --arg n "$source" '.[] | select(.name == $n) | .mute' <<< "$sources")

        # "GROUP<tab>LABEL<tab>FLAGS" per device. Outputs: the one in use
        # second, after the first other one, which starts selected (Enter
        # switches to it). Mics: the one in use first (Down, Enter: mute).
        items=() acts=() sel="" now=""
        add() {   # group label flags act name
          [ "$5" = "$last" ] && sel=''${#items[@]}
          items+=("$1"$'\t'"$2"$'\t'"$3") acts+=("$4 $5")
        }
        others=()
        while IFS=$'\t' read -r name d; do
          if [ "$name" = "$sink" ]; then
            now=$(label "$name" "$d")
          elif ! grep -Fxq -- "$name" "$hidden"; then
            others+=("$name"$'\t'"$(label "$name" "$d")")
          fi
        done < <(jq -r '.[] | [.name, .description // .name] | @tsv' <<< "$sinks")
        for o in "''${!others[@]}"; do
          IFS=$'\t' read -r name l <<< "''${others[$o]}"
          add output "$l" "" sink "$name"
          if [ "$o" = 0 ] && [ -n "$now" ]; then add output "$now" cur cursink "$sink"; fi
        done
        if [ "''${#others[@]}" = 0 ] && [ -n "$now" ]; then add output "$now" cur cursink "$sink"; fi

        mic=""
        others=()
        while IFS=$'\t' read -r name d; do
          if [ "$name" = "$source" ]; then
            mic=$(label "$name" "$d")
          elif ! grep -Fxq -- "$name" "$hidden"; then
            others+=("$name"$'\t'"$(label "$name" "$d")")
          fi
        done < <(jq -r '.[] | [.name, .description // .name] | @tsv' <<< "$sources")
        flags=cur; [ "$muted" = true ] && flags=cur,muted
        if [ -n "$mic" ]; then add input "$mic" "$flags" mute "$source"; fi
        for o in "''${others[@]}"; do
          IFS=$'\t' read -r name l <<< "$o"
          add input "$l" "" source "$name"
        done
        tag=""; [ "$muted" = true ] && tag=" (muted)"
        now="now: ''${now:-no output} · ''${mic:-no mic}$tag"

        count=$(grep -c . "$hidden" || true)
        if [ "$count" -gt 0 ]; then
          items+=($'\t'"show hidden ($count)"$'\t') acts+=("hidden -")
        fi

        # "ACTION N [NAME]"; nothing on Esc
        answer=$(printf '%s\n' "''${items[@]}" | ui --select "''${sel:-0}" --note "$now") || exit 0
        read -r what i new <<< "$answer"
        valid "$i" "''${#acts[@]}" || continue
        read -r kind name <<< "''${acts[$i]}"
        last=$name
        [ "$what $kind" = "pick sink" ] && last=""

        case "$what" in
          hide)
            # current devices can't be hidden
            case "$kind" in sink|source) ;; *) continue ;; esac
            [ -s "$hidden" ] && [ -n "$(tail -c1 "$hidden")" ] && echo >> "$hidden"
            echo "$name" >> "$hidden"
            continue ;;
          rename|reset)
            case "$kind" in sink|source|mute|cursink) ;; *) continue ;; esac
            drop_nickname "$name"
            [ "$what" = rename ] && [ -n "$new" ] && printf '%s = %s\n' "$name" "$new" >> "$names"
            continue ;;
          pick) ;;
          *) continue ;;
        esac

        case "$kind" in
          sink)
            # move streams that were on the old default
            old=$(jq -r --arg n "$sink" '.[] | select(.name == $n) | .index' <<< "$sinks")
            pactl set-default-sink "$name"
            pactl list short sink-inputs | while read -r id on _; do
              if [ "$on" = "$old" ]; then pactl move-sink-input "$id" "$name" || true; fi
            done ;;
          source)
            # same for recording streams on the old mic
            old=$(jq -r --arg n "$source" '.[] | select(.name == $n) | .index' <<< "$sources")
            pactl set-default-source "$name"
            pactl list short source-outputs | while read -r id on _; do
              if [ "$on" = "$old" ]; then pactl move-source-output "$id" "$name" || true; fi
            done ;;
          mute) pactl set-source-mute "$name" toggle ;;
          hidden)
            # Enter on a hidden device shows it again
            all=$(jq -s 'add' <<< "$sinks$sources")
            mapfile -t hnames < <(grep . "$hidden")
            hl=()
            for n in "''${hnames[@]}"; do
              d=$(desc "$all" "$n"); hl+=("hidden (enter shows one again)"$'\t'"$(label "$n" "''${d:-$n}")"$'\t')
            done
            answer=$(printf '%s\n' "''${hl[@]}" | ui --list) || continue
            read -r what j _ <<< "$answer"
            if [ "$what" != pick ] || ! valid "$j" "''${#hnames[@]}"; then continue; fi
            grep -Fxv -- "''${hnames[$j]}" "$hidden" > "$hidden.tmp" || true
            mv "$hidden.tmp" "$hidden" ;;
        esac
      done
    '';
  };

  # a layer-shell overlay like msqu's, so it shows over fullscreen windows
  audioMenu = pkgs.writeShellApplication {
    name = "audio-menu";
    runtimeInputs = [ pkgs.kitty ];
    text = ''
      exec kitty +kitten panel --edge=center-sized --layer=overlay --focus-policy=exclusive \
        --columns=760px --lines=340px --app-id=audio-menu ${lib.getExe loop}
    '';
  };
in
{
  wayland.windowManager.sway.config.keybindings."Mod4+Shift+a" = "exec ${lib.getExe audioMenu}";
}
