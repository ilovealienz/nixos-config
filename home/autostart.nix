# Apps started at login, per machine: the entries in ~/.config/autostart
# (nx autostart, or an app's own "start at login"), each after its
# X-GNOME-Autostart-Delay. Only the user's folder: /etc/xdg/autostart is
# left alone.
{ pkgs, lib, ... }:
let
  autostartRun = pkgs.writeShellApplication {
    name = "autostart-run";
    runtimeInputs = [ pkgs.coreutils pkgs.gnused pkgs.systemd ];
    text = ''
      dir="''${XDG_CONFIG_HOME:-$HOME/.config}/autostart"
      [ -d "$dir" ] || exit 0
      # what apps see, not this script's tools
      apps_path="/run/wrappers/bin:$HOME/.nix-profile/bin:/etc/profiles/per-user/$(id -un)/bin:/run/current-system/sw/bin:/var/lib/flatpak/exports/bin"

      for f in "$dir"/*.desktop; do
        [ -f "$f" ] || continue
        cmd="" delay=0 skip="" section=""
        while IFS= read -r line || [ -n "$line" ]; do
          if [[ $line == "["* ]]; then section=$line; continue; fi
          [ "$section" = "[Desktop Entry]" ] || continue
          case $line in
            Exec=*) cmd=''${line#Exec=} ;;
            X-GNOME-Autostart-Delay=*) delay=''${line#*=} ;;
            Hidden=true|X-GNOME-Autostart-enabled=false) skip=1 ;;
            OnlyShowIn=*) if [[ ";''${line#*=};" != *";sway;"* ]]; then skip=1; fi ;;
            NotShowIn=*) if [[ ";''${line#*=};" == *";sway;"* ]]; then skip=1; fi ;;
          esac
        done < "$f"
        [ -z "$skip" ] && [ -n "$cmd" ] || continue
        [[ $delay =~ ^[0-9]+$ ]] || delay=0

        # field codes and flatpak's @@ markers out
        cmd=$(sed -E 's/ @@[uf]?( |$)/ /g; s/ %[fFuUdDnNickvm]//g; s/%%/%/g' <<< "$cmd")
        # a /nix/store path goes stale after an update: its command by name
        first=''${cmd%% *}
        if [[ $first == /nix/store/*/bin/* ]] && PATH=$apps_path command -v "''${first##*/}" >/dev/null; then
          cmd="''${first##*/}''${cmd:''${#first}}"
        fi

        name=$(basename "$f" .desktop | sed 's/[^A-Za-z0-9._-]/_/g')
        timer=()
        if [ "$delay" -gt 0 ]; then
          timer=(--on-active="''${delay}s" --timer-property=AccuracySec=100ms --timer-property=RemainAfterElapse=no)
        fi
        systemd-run --user --quiet --collect --unit="autostart-$name.service" "''${timer[@]}" \
          --setenv=PATH="$apps_path" -- ${pkgs.bash}/bin/sh -c "exec $cmd" \
          || echo "$name: not started (already running?)" >&2
      done
    '';
  };
in
{
  systemd.user.services.autostart = {
    Unit = {
      Description = "Start the apps in ~/.config/autostart";
      After = "sway-session.target";
      PartOf = "sway-session.target";
      # once per login: a rebuild doesn't start the apps again
      X-SwitchMethod = "keep-old";
    };
    Service = {
      Type = "oneshot";
      RemainAfterExit = true;
      ExecStart = lib.getExe autostartRun;
    };
    Install.WantedBy = [ "sway-session.target" ];
  };
}
