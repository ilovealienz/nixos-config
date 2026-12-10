{ ... }:
{
  imports = [ ../../hardware/laptop.nix ../../hardware/intel.nix ];

  home-manager.users.pc.imports = [ ./monitors.nix ];
}
