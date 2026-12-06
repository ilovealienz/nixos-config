# Prism Launcher theme "Desktop": Fluent-Dark (../pkgs/prism-theme/, MIT, see
# its README) in theme.colors. Pick it in Prism's Settings > Launcher > Theme.
{ pkgs, lib, osConfig, ... }:
let
  c = osConfig.theme.colors;
  src = ../pkgs/prism-theme;
  ch = h: i: lib.fromHexString (builtins.substring i 2 h);
  rgb = h: lib.concatMapStringsSep ", " (i: toString (ch h i)) [ 0 2 4 ];
  # bg scaled towards black, so it keeps the palette's tint (bgDark is greyer)
  darker = h: t: lib.concatMapStrings (i:
    let s = lib.toLower (lib.toHexString (builtins.floor (ch h i * t + 0.5)));
    in if builtins.stringLength s == 1 then "0${s}" else s) [ 0 2 4 ];
  list = darker c.bg (if osConfig.theme.variant == "dark" then 0.78 else 0.95);

  # Fluent-Dark's colours and fonts, and ours
  swaps = {
    "#202020" = "#${c.bg}";
    "#1f1f1f" = "#${c.bg}";
    "rgb(44, 44, 44)" = "#${c.bgAlt}";
    "rgb(0, 0, 0)" = "#${c.surface}";
    "#ffffff" = "#${c.fg}";
    "#FFFFFF" = "#${c.fg}";
    "color: white" = "color: #${c.fg}";
    "#d8d8d8" = "#${c.fg}";
    "#c8c8c8" = "#${c.muted}";
    "#aaaaaa" = "#${c.muted}";
    "rgba(150, 150, 150" = "rgba(${rgb c.muted}";
    # white tints, in the text colour
    "rgba(255, 255, 255" = "rgba(${rgb c.fg}";
    "#60cdff" = "#${c.accent}";
    "#5abce8" = "#${c.accent}";
    "#53aad2" = "#${c.selectionBg}";
    "#4cac77" = "#${c.green}";
    "#707070" = "#${c.muted}";
    "#848484" = "#${c.muted}";
    "#646464" = "#${c.surface}";
    "#606060" = "#${c.surface}";
    "#505050" = "#${c.surface}";
    "#454545" = "#${c.surface}";
    "#434343" = "#${c.surface}";
    "#404040" = "#${c.surface}";
    "#353535" = "#${c.bgAlt}";
    "\"Segoe UI Variable Text Semibold\", \"Segoe UI\", serif" = "\"Inter\", sans-serif";
    "\"Segoe UI Variable Small\", serif" = "\"Inter\", sans-serif";
  };
  css = builtins.replaceStrings (lib.attrNames swaps) (lib.attrValues swaps) (builtins.readFile (src + "/themeStyle.css"));

  json = builtins.toJSON {
    name = "Desktop";
    widgets = "Fusion";
    colors = {
      Window = "#${c.bg}";
      WindowText = "#${c.fg}";
      Base = "#${list}";
      AlternateBase = "#${c.bgAlt}";
      Text = "#${c.fg}";
      Button = "#${c.bgAlt}";
      ButtonText = "#${c.fg}";
      BrightText = "#${c.red}";
      Highlight = "#${c.accent}";
      HighlightedText = "#${c.onAccent}";
      Link = "#${c.accent}";
      ToolTipBase = "#${c.bgAlt}";
      ToolTipText = "#${c.fg}";
      fadeAmount = 0.5;
      fadeColor = "#${c.surface}";
    };
  };

  # its marks are drawn white or black for a dark theme
  theme = pkgs.runCommandLocal "prism-theme-desktop" { nativeBuildInputs = [ pkgs.imagemagick ]; } ''
    mkdir -p $out/resources
    cp ${pkgs.writeText "themeStyle.css" css} $out/themeStyle.css
    cp ${pkgs.writeText "theme.json" json} $out/theme.json
    for f in ${src}/resources/*.png; do
      n=$(basename "$f")
      case "$n" in
        *Disabled*) col=${c.muted} ;;
        CheckBox* | RadioButton* | ToggleSwitchOn*) col=${c.onAccent} ;;
        ComboBox* | SpinBox* | TreeView* | NextMonth* | PrevMonth* | ToggleSwitchOff*) col=${c.fg} ;;
        *) cp "$f" "$out/resources/$n"; continue ;;
      esac
      magick "$f" -fill "#$col" -colorize 100 "$out/resources/$n"
    done
  '';
in
{
  # copied, as the flatpak can't follow links into /nix/store
  home.activation.prismTheme = lib.hm.dag.entryAfter [ "writeBoundary" ] ''
    d="$HOME/.var/app/org.prismlauncher.PrismLauncher/data/PrismLauncher/themes"
    run mkdir -p "$d"
    run rm -rf "$d/Desktop"
    run cp -rL --no-preserve=mode ${theme} "$d/Desktop"
  '';
}
