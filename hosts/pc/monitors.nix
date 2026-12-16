# the pc's screens, for both its hosts (pc, pc-nvidia)
{ ... }:
let
  # by make, model and serial: right whichever port each is plugged into
  main = "Microstep MSI G24C6 0x00000616";
  left = "Microstep MSI G2422C BB3H143C00184";
  top = "LG Electronics LG HDR 4K 0x0000A724";
in
{
  wayland.windowManager.sway = {
    config = {
      output = {
        # 4K at 1440p on top, two 1080p below; the 144Hz one is main
        ${main} = { mode = "1920x1080@143.855Hz"; position = "1920 1440"; scale = "1"; };
        ${left} = { mode = "1920x1080@165.001Hz"; position = "0 1440";    scale = "1"; };
        ${top}  = { mode = "2560x1440@59.951Hz";  position = "1600 0";    scale = "1"; };
      };
      workspaceOutputAssign = [
        { workspace = "1"; output = main; }
        { workspace = "2"; output = left; }
        { workspace = "3"; output = top; }
      ];
    };

    extraConfig = ''
      # each monitor starts on its own workspace
      exec swaymsg 'focus output "${top}"; workspace 3; focus output "${left}"; workspace 2; focus output "${main}"; workspace 1'
    '';
  };
}
