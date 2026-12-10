# Any x86_64 UEFI machine: the shared base with no hardware modules or
# monitors file (sway uses each screen's preferred mode). The bootstrap
# writes its hardware config, which is never committed
{ ... }:
{
  imports = [ (import ../../hardware/find-config.nix ./.) ];
}
