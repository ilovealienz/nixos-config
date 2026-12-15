{ pkgs, ... }:
{
  programs.sway = {
    enable = true;
    wrapperFeatures.gtk = true;
    extraPackages = [ ];        # no default foot/dmenu
    # only stops sway's warning bar on NVIDIA; nothing on AMD or Intel
    extraOptions = [ "--unsupported-gpu" ];
  };
  programs.dconf.enable = true;

  services.displayManager.ly.enable = true;

  # G502 X PLUS sends several scroll steps per notch with hi-res scrolling.
  # Named once Logitech's wireless driver takes it over, else its receiver.
  environment.etc."libinput/local-overrides.quirks".text = ''
    [Logitech G502 X PLUS]
    MatchName=*G502 X PLUS*
    AttrEventCode=-REL_WHEEL_HI_RES;-REL_HWHEEL_HI_RES;

    [Logitech LIGHTSPEED receiver]
    MatchBus=usb
    MatchVendor=0x046D
    MatchProduct=0xC547
    AttrEventCode=-REL_WHEEL_HI_RES;-REL_HWHEEL_HI_RES;
  '';

  services.blueman.enable = true;
  # secret store for app logins (Spotifast); ly unlocks it at login
  services.gnome.gnome-keyring.enable = true;
  # sway doesn't run autostart entries, so without this D-Bus starts a second daemon
  systemd.user.services.gnome-keyring-secrets = {
    description = "gnome-keyring secret store";
    wantedBy = [ "sway-session.target" ];
    partOf = [ "sway-session.target" ];
    serviceConfig = {
      Type = "oneshot";
      ExecStart = "/run/wrappers/bin/gnome-keyring-daemon --start --components=secrets";
    };
  };
  security.polkit.enable = true;

  environment.sessionVariables = {
    XDG_CURRENT_DESKTOP = "sway";
    DESKTOP_SESSION = "sway";
    NIXOS_OZONE_WL = "1";
    TERMINAL = "kitty";
    # OpenAL's PipeWire output has no app name, so Vesktop can't list it
    ALSOFT_DRIVERS = "pulse";
  };

  # portals: gtk for most things, wlr for screen sharing and screenshots
  xdg.portal = {
    enable = true;
    # links from sandboxed apps (Steam) open in the normal browser
    xdgOpenUsePortal = true;
    config.common.default = "*";
    wlr = {
      enable = true;
      settings.screencast = {
        chooser_type = "dmenu";
        chooser_cmd = "${pkgs.callPackage ../pkgs/share-chooser.nix { }}/bin/share-chooser";
      };
    };
    extraPortals = [ pkgs.xdg-desktop-portal-gtk ];
    config.sway = {
      default = [ "gtk" ];
      "org.freedesktop.impl.portal.ScreenCast" = [ "wlr" ];
      "org.freedesktop.impl.portal.Screenshot" = [ "wlr" ];
    };
  };

  fonts.packages = with pkgs; [
    nerd-fonts.monaspace
    inter
    dejavu_fonts
    noto-fonts
    noto-fonts-color-emoji
  ];

  # icons and cursor are here too for root's apps (root-theme.nix)
  environment.systemPackages = with pkgs; [
    # core stack
    wmenu
    polkit_gnome

    # utilities
    wl-clipboard
    grim
    slurp
    playerctl
    brightnessctl
    pavucontrol
    libnotify
    imv
    xarchiver
    thunar-archive-plugin
    zip
    unzip
    p7zip
    unrar

    # cursor + icons + gtk plumbing
    bibata-cursors
    gruvbox-plus-icons
    gsettings-desktop-schemas
    glib

    # file manager
    thunar
    tumbler
  ];
}
