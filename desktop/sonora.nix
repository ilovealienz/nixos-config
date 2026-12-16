# Sonora's "Desktop" theme, from the theme's colours (pick it in Sonora's
# Appearance settings). Copied in as a real file: Sonora skips links, and
# can't see the store from its sandbox.
{ pkgs, lib, osConfig, ... }:
let
  c = osConfig.theme.colors;
  col = name: "#${c.${name}}";
  # with an alpha as two hex digits
  see = name: alpha: "#${c.${name}}${alpha}";
  # between two colours: t of the way from a to b
  mix = a: b: t:
    let
      ch = h: i: lib.fromHexString (builtins.substring i 2 h);
      pad = s: if builtins.stringLength s == 1 then "0${s}" else s;
      one = i: pad (lib.toLower (lib.toHexString (builtins.floor (ch c.${a} i * (1 - t) + ch c.${b} i * t + 0.5))));
    in "#" + one 0 + one 2 + one 4;
  # secondary text: muted alone is too faint to read at Sonora's sizes
  soft = mix "fg" "muted" 0.5;
  # the panels a little darker than the frame around them, keeping bg's tint
  inside =
    let
      t = if osConfig.theme.variant == "dark" then 0.85 else 0.97;
      ch = i: lib.fromHexString (builtins.substring i 2 c.bg);
      pad = s: if builtins.stringLength s == 1 then "0${s}" else s;
      one = i: pad (lib.toLower (lib.toHexString (builtins.floor (ch i * t + 0.5))));
    in "#" + one 0 + one 2 + one 4;

  theme = pkgs.writeText "sonora-desktop.json" (builtins.toJSON {
    name = "Desktop";
    author = "ilovealienz";
    version = 1;
    theme = {
      background = inside;
      foreground = col "fg";
      border = see "surface" "66";
      muted = col "surface";
      overlay = "#0000008c";
      overlay_foreground = col "fgBright";
      muted_foreground = soft;
      secondary = col "bgAlt";
      secondary_hover = see "surface" "66";
      secondary_active = see "surface" "99";
      primary = col "accent";
      primary_foreground = col "onAccent";
      primary_hover = see "accent" "b3";
      danger = col "red";
      danger_foreground = col "bgDark";
      danger_hover = see "red" "b3";
      popover = col "bgAlt";
      popover_foreground = col "fg";
      progress_bar = col "accent";
      selection = col "selectionBg";
      # the frame around the panels
      sidebar = col "bg";
      sidebar_accent = see "surface" "66";
      sidebar_border = col "bgAlt";
      title_bar_border = col "bgAlt";
      table_head = "${inside}e6";
      table_head_foreground = soft;
      table_row_border = see "bgAlt" "b3";
      table_hover = see "surface" "66";
      table_active = see "accent" "33";
      table_active_border = col "accent";
      status_error = col "red";
      status_success = col "green";
      status_warning = col "yellow";
      status_info = col "blue";
    };
  });
in
{
  # only once Sonora's been installed
  home.activation.sonoraTheme = lib.hm.dag.entryAfter [ "writeBoundary" ] ''
    app="$HOME/.var/app/io.github.nolight132.sonora"
    if [ -d "$app" ]; then
      run mkdir -p "$app/config/sonora/themes"
      run install -m 644 ${theme} "$app/config/sonora/themes/desktop.json"
    fi
  '';
}
