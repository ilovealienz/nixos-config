{
  description = "ilovealienz's NixOS config";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

    home-manager = {
      url = "github:nix-community/home-manager/release-26.11";
      inputs.nixpkgs.follows = "nixpkgs";
    };

    veyamoox = {
      url = "github:ilovealienz/VeyAmoox";
      inputs.nixpkgs.follows = "nixpkgs";
    };

    # driver for the Elgato 4K60 Pro MK.2 (hardware.sc0710, hosts/pc/shared.nix)
    sc0710 = {
      url = "github:Nakildias/sc0710";
      inputs.nixpkgs.follows = "nixpkgs";
    };

    # Claude desktop (pkgs.claude-desktop, programs/dev.nix)
    claude-desktop = {
      url = "github:patrickjaja/claude-desktop-extra";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { nixpkgs, home-manager, veyamoox, sc0710, claude-desktop, ... }:
  let
    system = "x86_64-linux";

    sharedModules = [
      home-manager.nixosModules.home-manager
      { home-manager.useGlobalPkgs = true; }
      { nixpkgs.overlays = [ veyamoox.overlays.default ]; }
      {
        nixpkgs.overlays = [
          (final: _: {
            # with the local Cowork VM (the same QEMU and virtiofsd as
            # libvirt), without Node and the fallbacks for other desktops
            claude-desktop = claude-desktop.packages.${system}.default.override {
              inherit (final) qemu virtiofsd OVMF;
              nodejs = null; imagemagick = null; ydotool = null; gjs = null;
            };
          })
        ];
      }
      sc0710.nixosModules.default
      # its TPM access option (programs/dev.nix)
      claude-desktop.nixosModules.default
    ];

    mkHost = { hostname, extraModules ? [] }:
      nixpkgs.lib.nixosSystem {
        inherit system;
        modules = sharedModules ++ extraModules ++ [
          ./configuration.nix
          { networking.hostName = hostname; }
        ];
      };
  in {
    # every folder in hosts/ is a host, named after its folder
    nixosConfigurations = builtins.mapAttrs
      (hostname: _: mkHost { inherit hostname; extraModules = [ ./hosts/${hostname} ]; })
      (nixpkgs.lib.filterAttrs (_: type: type == "directory") (builtins.readDir ./hosts));
  };
}
