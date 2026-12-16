{ lib, ... }:
{
  # Brave flatpak on X11 (fullscreen bug on native Wayland)
  home.activation.braveFlags = lib.hm.dag.entryAfter ["writeBoundary"] ''
    d="$HOME/.var/app/com.brave.Browser/config"
    mkdir -p "$d"
    echo "--ozone-platform=x11" > "$d/brave-flags.conf"
  '';
}
