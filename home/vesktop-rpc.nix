# Vesktop's Rich Presence for other flatpaks (Prism), which only see the
# Discord flatpak's folder (hard link), and for native apps (symlink), redone
# each time Vesktop makes a new socket
{ pkgs, ... }:
let
  link = pkgs.writeShellApplication {
    name = "vesktop-rpc-link";
    runtimeInputs = [ pkgs.coreutils ];
    text = ''
      s="$XDG_RUNTIME_DIR/.flatpak/dev.vencord.Vesktop/xdg-run/discord-ipc-0"
      d="$XDG_RUNTIME_DIR/app/com.discordapp.Discord"
      [ -S "$s" ] || exit 0
      mkdir -p "$d"
      [ "$s" -ef "$d/discord-ipc-0" ] || ln -f "$s" "$d/discord-ipc-0"
      # a real socket there is a native client's: left alone
      n="$XDG_RUNTIME_DIR/discord-ipc-0"
      if [ -L "$n" ] || [ ! -e "$n" ]; then ln -sfn "$s" "$n"; fi
    '';
  };
in
{
  systemd.user.paths.vesktop-rpc = {
    Unit.Description = "Vesktop's Rich Presence socket appearing";
    Path.PathChanged = "%t/.flatpak/dev.vencord.Vesktop/xdg-run";
    Install.WantedBy = [ "default.target" ];
  };
  systemd.user.services.vesktop-rpc = {
    Unit.Description = "Link Vesktop's Rich Presence socket for other apps";
    Service = {
      Type = "oneshot";
      ExecStart = "${link}/bin/vesktop-rpc-link";
    };
  };
}
