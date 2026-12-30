# Super+Shift+A: audio menu, outputs and mics as rows (audio-ui from msqu, in a
# kitty panel). Arrows move, Enter switches (current mic: mute), n toggles the
# noise filter on a mic, r renames, h hides, x resets a name. Settings in
# ~/.config/uwuaudio.
{ config, pkgs, lib, osConfig, ... }:
let
  colours = pkgs.writeText "audio-ui.conf"
    (lib.concatStrings (lib.mapAttrsToList (n: v: "color ${n} ${v}\n") osConfig.theme.colors));

  # RNNoise on the mics listed in ~/.config/uwuaudio/noise: a "(noise filter)"
  # source per mic, made the default by the menu while that mic is in use.
  # Smart filters would be neater, but skip split inputs like the Scarlett's
  # Mic1/Mic2. Both channels are mixed in, so a stereo mic or a mic on the
  # right input isn't lost. All three RNNoise controls are set: the plugin's
  # defaults add 50 ms of latency.
  noiseFilter = pkgs.writeShellApplication {
    name = "uwuaudio-noise";
    runtimeInputs = [ osConfig.services.pipewire.package pkgs.pulseaudio pkgs.jq pkgs.coreutils ];
    text = ''
      list="${config.xdg.configHome}/uwuaudio/noise"
      conf="$XDG_RUNTIME_DIR/uwuaudio-noise.conf"
      sources=$(pactl -f json list sources 2>/dev/null || echo '[]')

      {
        printf '%s\n' 'context.spa-libs = { audio.convert.* = audioconvert/libspa-audioconvert support.* = support/libspa-support }' \
          'context.modules = [' \
          '{ name = libpipewire-module-rt args = { } flags = [ ifexists nofail ] }' \
          '{ name = libpipewire-module-protocol-native }' \
          '{ name = libpipewire-module-client-node }' \
          '{ name = libpipewire-module-adapter }'
        while IFS= read -r mic; do
          mic=''${mic%$'\r'}
          [[ $mic =~ ^[A-Za-z0-9._:+-]+$ ]] || continue
          desc=$(jq -r --arg n "$mic" 'map(select(.name == $n))[0].description // $n | gsub("[\"\\\\\u0000-\u001f]"; "")' <<< "$sources")
          cat <<CONF
      { name = libpipewire-module-filter-chain
        args = {
          node.description = "$desc (noise filter)"
          media.name = "$desc (noise filter)"
          filter.graph = {
            nodes = [ {
              type = builtin
              name = mix
              label = mixer
              control = { "Gain 1" = 0.5 "Gain 2" = 0.5 }
            } {
              type = ladspa
              name = rnnoise
              plugin = "${pkgs.rnnoise-plugin.ladspa}/lib/ladspa/librnnoise_ladspa.so"
              label = noise_suppressor_mono
              control = { "VAD Threshold (%)" = 90.0 "VAD Grace Period (ms)" = 200 "Retroactive VAD Grace (ms)" = 20 }
            } ]
            links = [ { output = "mix:Out" input = "rnnoise:Input" } ]
            inputs = [ "mix:In 1" "mix:In 2" ]
            outputs = [ "rnnoise:Output" ]
          }
          capture.props = {
            node.name = "uwuaudio.noise.capture.$mic"
            target.object = "$mic"
            audio.channels = 2
            audio.position = [ FL FR ]
            node.passive = true
            node.dont-fallback = true
            node.linger = true
            audio.rate = 48000
          }
          playback.props = {
            node.name = "uwuaudio.noise.$mic"
            media.class = Audio/Source
            audio.channels = 1
            audio.position = [ MONO ]
            audio.rate = 48000
          }
        }
      }
      CONF
        done < <(sort -u "$list" 2>/dev/null)
        echo ']'
      } > "$conf"

      exec pipewire -c "$conf"
    '';
  };

  # after the filters start (login, toggles, WirePlumber restarts): if the
  # default mic has its filter on, makes the filter the default
  noiseDefault = pkgs.writeShellApplication {
    name = "uwuaudio-noise-default";
    runtimeInputs = [ pkgs.pulseaudio pkgs.jq pkgs.coreutils pkgs.gnugrep ];
    text = ''
      list="${config.xdg.configHome}/uwuaudio/noise"
      for _ in $(seq 50); do
        def=$(pactl get-default-source) || exit 0
        case $def in uwuaudio.noise.*) exit 0 ;; esac
        grep -Fxq -- "$def" "$list" || exit 0
        if pactl list short sources | cut -f2 | grep -Fx -- "uwuaudio.noise.$def" > /dev/null; then
          old=$(pactl -f json list sources | jq -r --arg n "$def" '.[] | select(.name == $n) | .index')
          pactl set-default-source "uwuaudio.noise.$def"
          pactl -f json list source-outputs | jq -r \
            '.[] | select(.properties["node.name"] // "" | startswith("uwuaudio.noise.") | not)
              | "\(.index) \(.source)"' | while read -r id on; do
            if [ "$on" = "$old" ]; then pactl move-source-output "$id" "uwuaudio.noise.$def" || true; fi
          done
          exit 0
        fi
        sleep 0.1
      done
    '';
  };

  loop = pkgs.writeShellApplication {
    name = "audio-menu-loop";
    runtimeInputs = [ config.my.msquUi pkgs.pulseaudio pkgs.jq pkgs.coreutils pkgs.gnugrep pkgs.gawk pkgs.libnotify osConfig.systemd.package ];
    text = ''
      cfg="${config.xdg.configHome}/uwuaudio"
      hidden="$cfg/hidden" names="$cfg/names" noise="$cfg/noise"
      mkdir -p "$cfg"; touch "$hidden" "$noise"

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
      filtered() { grep -Fxq -- "$1" "$noise"; }
      running() { pactl list short sources | cut -f2 | grep -Fx -- "uwuaudio.noise.$1" > /dev/null; }
      # the mic's noise filter when it's on, else the mic
      use() { if filtered "$1" && running "$1"; then echo "uwuaudio.noise.$1"; else echo "$1"; fi; }
      # makes $2 the default and moves recording streams over from $1
      switch_source() {
        local old
        old=$(pactl -f json list sources | jq -r --arg n "$1" '.[] | select(.name == $n) | .index')
        pactl set-default-source "$2"
        pactl -f json list source-outputs | jq -r \
          '.[] | select(.properties["node.name"] // "" | startswith("uwuaudio.noise.") | not)
            | "\(.index) \(.source)"' | while read -r id on; do
          if [ "$on" = "$old" ]; then pactl move-source-output "$id" "$2" || true; fi
        done
      }
      ui() { audio-ui --config ${colours} --frame "$@"; }

      last=""   # the device acted on, selected again (not after switching output)
      while :; do
        if ! sink=$(pactl get-default-sink); then
          notify-send -a audio "audio menu" "can't reach PipeWire"
          exit 1
        fi
        defsrc=$(pactl get-default-source)
        source=''${defsrc#uwuaudio.noise.}   # the mic, also while its filter is the default
        sinks=$(pactl -f json list sinks)
        sources=$(pactl -f json list sources \
          | jq 'map(select((.name | endswith(".monitor")) or (.name | startswith("uwuaudio.noise.")) | not))')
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
        filtered "$source" && flags+=,noise
        if [ -n "$mic" ]; then add input "$mic" "$flags" mute "$source"; fi
        for o in "''${others[@]}"; do
          IFS=$'\t' read -r name l <<< "$o"
          flags=""; filtered "$name" && flags=noise
          add input "$l" "$flags" source "$name"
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
          noise)
            case "$kind" in mute|source) ;; *) continue ;; esac
            if filtered "$name"; then
              if [ "$defsrc" = "uwuaudio.noise.$name" ]; then switch_source "$defsrc" "$name"; fi
              grep -Fxv -- "$name" "$noise" > "$noise.tmp" || true
              mv "$noise.tmp" "$noise"
              # stops it when the list is empty
              systemctl --user restart uwuaudio-noise.service || true
              continue
            fi
            [ -s "$noise" ] && [ -n "$(tail -c1 "$noise")" ] && echo >> "$noise"
            echo "$name" >> "$noise"
            systemctl --user restart uwuaudio-noise.service || true
            up=""
            for _ in $(seq 30); do
              if running "$name"; then up=1; break; fi
              sleep 0.1
            done
            if [ -z "$up" ]; then
              notify-send -a audio "audio menu" "noise filter didn't start (journalctl --user -u uwuaudio-noise)"
            elif [ "$name" = "$source" ]; then
              switch_source "$defsrc" "uwuaudio.noise.$name"
            fi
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
          source) switch_source "$defsrc" "$(use "$name")" ;;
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

  # like PipeWire's own filter-chain.service
  systemd.user.services.uwuaudio-noise = {
    Unit = {
      Description = "Noise filter on the mics picked in the audio menu";
      After = [ "pipewire.service" "pipewire-session-manager.service" ];
      BindsTo = [ "pipewire.service" ];
      PartOf = [ "wireplumber.service" ];
      ConditionFileNotEmpty = "${config.xdg.configHome}/uwuaudio/noise";
    };
    Service = {
      ExecStart = lib.getExe noiseFilter;
      ExecStartPost = lib.getExe noiseDefault;
      Restart = "on-failure";
      Slice = "session.slice";
    };
    # comes back with PipeWire and WirePlumber
    Install.WantedBy = [ "default.target" "pipewire.service" "wireplumber.service" ];
  };
}
