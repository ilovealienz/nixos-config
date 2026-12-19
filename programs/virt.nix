{ pkgs, ... }:

{
  programs.virt-manager.enable = true;
  # the VM display never grabs the keyboard or mouse, so sway's keys always
  # work (the Windows key and Alt+Tab stay with sway)
  programs.virt-manager.package = pkgs.symlinkJoin {
    name = "virt-manager";
    paths = [ pkgs.virt-manager ];
    nativeBuildInputs = [ pkgs.makeWrapper ];
    postBuild = "wrapProgram $out/bin/virt-manager --set SPICE_NOGRAB 1";
    meta.mainProgram = "virt-manager";
  };

  virtualisation.libvirtd = {
    enable = true;
    qemu.vhostUserPackages = with pkgs; [ virtiofsd ];
  };

  virtualisation.spiceUSBRedirection.enable = true;

  environment.systemPackages = with pkgs; [
    virtio-win
  ];

  users.groups.libvirtd.members = [ "pc" ];

  # guests get DHCP and DNS from the host, nothing else of it
  networking.firewall.interfaces.virbr0 = {
    allowedUDPPorts = [ 53 67 ];
    allowedTCPPorts = [ 53 ];
  };

  systemd.services.libvirtd-default-net = {
    after = [ "libvirtd.service" ];
    requires = [ "libvirtd.service" ];
    wantedBy = [ "multi-user.target" ];
    serviceConfig.Type = "oneshot";
    script = ''
      ${pkgs.libvirt}/bin/virsh net-autostart default || true
      ${pkgs.libvirt}/bin/virsh net-start default || true
    '';
  };
}
