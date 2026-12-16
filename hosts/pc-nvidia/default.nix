# pc-nvidia: the pc with an NVIDIA card (RTX 4070). Its setup is the pc's
# (../pc/shared.nix)
{ ... }:
{
  imports = [
    (import ../../hardware/find-config.nix ./.)
    ../../hardware/nvidia.nix
    ../pc/shared.nix
  ];

  hardware.nvidia.open = true;

  home-manager.users.pc.imports = [ ../pc/monitors.nix ];

  # other disks, not mounted:
  # fileSystems."/mnt/1.8TB" = { device = "/dev/disk/by-label/1.8TB"; fsType = "auto"; options = [ "nosuid" "nodev" "nofail" "x-gvfs-show" ]; };
  # fileSystems."/mnt/NTFSGames" = { device = "/dev/disk/by-label/NTFSGames"; fsType = "auto"; options = [ "nosuid" "nodev" "nofail" "x-gvfs-show" ]; };
}
