{ config, lib, osConfig, pkgs, ... }:
let
  c = osConfig.theme.colors;

  # apps kept at the top of Super+R, first one highest, by desktop file name
  # (io.gitlab.librewolf-community.desktop is "io.gitlab.librewolf-community")
  pins = [
    "io.gitlab.librewolf-community"
    "sh.cider.Cider"
    "spotifast"
    "dev.vencord.Vesktop"
    "signal"
    "steam"
    "org.prismlauncher.PrismLauncher"
    "ferdium"
    "com.usebottles.bottles"
    "com.brave.Browser"
    "mpv"
    "io.missioncenter.MissionCenter"
    "ai.storyteller.photocraft"
    "org.vinegarhq.Sober"
  ];

  # Super+R's launch counts (sway.nix passes it with --cache): in
  # ~/.local/state, so cache cleaners don't reset them
  cache = "${config.xdg.stateHome}/fuzzel";
in
{
  home.activation.fuzzelPins = lib.hm.dag.entryAfter [ "writeBoundary" ] ''
    run ${pkgs.python3}/bin/python3 ${../scripts/fuzzel/pins.py} \
      ${lib.escapeShellArg cache} ${lib.escapeShellArg "${config.xdg.cacheHome}/fuzzel"} \
      ${pkgs.writeText "fuzzel-pins.json" (builtins.toJSON pins)}
  '';

  programs.fuzzel = {
    enable = true;
    settings = {
      main = {
        exit-on-keyboard-focus-loss = "no";
        font = "Inter:size=12";
        terminal = "kitty";
        layer = "overlay";
        icons-enabled = "no";
        x-margin = 8;
        y-margin = 26;              # just below the bar (26px, waybar.nix)
        width = 35;
        horizontal-pad = 20;
        vertical-pad = 12;
        inner-pad = 8;
      };
      colors = {
        background = "${c.bg}ee";
        text = "${c.fg}ff";
        match = "${c.accent}ff";
        selection = "${c.surface}ff";
        selection-text = "${c.fgBright}ff";
        selection-match = "${c.accent}ff";
        border = "${c.accent}ff";
      };
      border = {
        width = 2;
        radius = 0;
      };
    };
  };
}
