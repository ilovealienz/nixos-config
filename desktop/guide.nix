# This config's guide, docs/guide.html, in the theme's colours: nx guide.
# Copied out of the store and handed to the browser flatpak through the
# file portal, since flatpaks can't see the store.
{ pkgs, lib, osConfig, ... }:
let
  c = osConfig.theme.colors;
  names = [ "bg" "bgAlt" "surface" "fg" "fgBright" "muted" "accent" "red" "green" ];
  page = pkgs.writeText "guide.html" (builtins.replaceStrings
    (map (n: "@${n}@") names) (map (n: c.${n}) names)
    (builtins.readFile ../docs/guide.html));

  guide = pkgs.writeShellApplication {
    name = "nxguide";
    runtimeInputs = [ pkgs.coreutils pkgs.util-linux pkgs.xdg-utils ];
    text = ''
      f="''${XDG_DATA_HOME:-$HOME/.local/share}/nx/guide.html"
      mkdir -p "$(dirname "$f")"
      install -m 644 ${page} "$f"
      for id in io.gitlab.librewolf-community com.brave.Browser; do
        if command -v flatpak >/dev/null && flatpak info "$id" >/dev/null 2>&1; then
          setsid -f flatpak run --file-forwarding "$id" @@ "$f" @@ >/dev/null 2>&1
          exit 0
        fi
      done
      setsid -f xdg-open "$f" >/dev/null 2>&1
    '';
  };
in
{
  nx.tools.guide = guide;
}
