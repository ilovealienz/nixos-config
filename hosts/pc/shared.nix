# The pc's setup, shared by its hosts: pc (AMD) and pc-nvidia. Each host
# keeps its own GPU, hardware config and monitors.nix.
{ config, pkgs, lib, ... }:

{
  imports = [ ../../programs/virt.nix ];

  # second boot entry on the newest kernel
  specialisation.latest-kernel.configuration = {
    boot.kernelPackages = lib.mkForce pkgs.linuxPackages_latest;
    # lets nh rebuild into it
    environment.etc."specialisation".text = "latest-kernel";
  };

  # rebuilding from a specialisation leaves the boot default on an older
  # generation: the newest normal entry, by the contents (26.11 names entries
  # by hash, not generation)
  boot.loader.systemd-boot.extraInstallCommands = ''
    esp=${config.boot.loader.efi.efiSysMountPoint}
    best="" bestn=-1
    for f in "$esp"/loader/entries/nixos-*.conf; do
      [ -f "$f" ] || continue
      ${pkgs.gnugrep}/bin/grep -qx 'title NixOS' "$f" || continue
      n=$(${pkgs.gnused}/bin/sed -n 's/^version Generation \([0-9]*\) .*/\1/p' "$f")
      if [ -n "$n" ] && [ "$n" -gt "$bestn" ]; then
        bestn=$n best=''${f##*/}
      fi
    done
    if [ -n "$best" ]; then
      ${pkgs.gnused}/bin/sed -i "s/^default .*/default $best/" "$esp/loader/loader.conf"
    fi
  '';

  # sway without direct scanout, for fullscreen gamescope (sway#8929)
  services.displayManager.sessionPackages = [
    ((pkgs.writeTextDir "share/wayland-sessions/sway-noscanout.desktop" ''
      [Desktop Entry]
      Name=Sway (no direct scanout)
      Comment=for gamescope in fullscreen
      Exec=env WLR_SCENE_DISABLE_DIRECT_SCANOUT=1 sway
      Type=Application
      DesktopNames=sway;wlroots
    '').overrideAttrs { passthru.providedSessions = [ "sway-noscanout" ]; })
  ];

  # Elgato 4K60 Pro MK.2 capture card, built for each kernel
  hardware.sc0710.enable = true;

  # Sunshine game streaming
  services.sunshine.openFirewall = true;

  # Minecraft server
  networking.firewall.allowedTCPPorts = [ 25567 ];
  networking.firewall.allowedUDPPorts = [ 25567 ];

  fileSystems."/mnt/Shared" = {
    device = "/dev/disk/by-label/Shared";
    fsType = "auto";
    options = [ "nosuid" "nodev" "nofail" "x-gvfs-show" ];
  };

  fileSystems."/mnt/NVME2" = {
    device = "/dev/disk/by-label/NVME2";
    fsType = "auto";
    options = [ "nosuid" "nodev" "nofail" "x-gvfs-show" ];
  };

  fileSystems."/mnt/NVME3" = {
    device = "/dev/disk/by-label/NVME3";
    fsType = "auto";
    options = [ "nosuid" "nodev" "nofail" "x-gvfs-show" ];
  };
}
