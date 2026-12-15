{ ... }:

{
  imports = [ (import ../../hardware/find-config.nix ./.) ../../hardware/amd.nix ./shared.nix ];

  home-manager.users.pc.imports = [ ./monitors.nix ];
}
