# Stands in for a host's hardware config that isn't on this machine, so
# nxcheck can still evaluate that host here. Never switched to: nxrebuild
# stops when this machine has no hardware config of its own
{ ... }:
{
  fileSystems."/" = { device = "/dev/disk/by-label/nixos"; fsType = "ext4"; };
  fileSystems."/boot" = { device = "/dev/disk/by-label/boot"; fsType = "vfat"; };
}
