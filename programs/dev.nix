{ pkgs, ... }:
{
  environment.systemPackages = with pkgs; [
    rustup
    go
    python3
    cloudflared
    whois
    blender
    claude-desktop    # claude-desktop-extra (flake.nix)
  ];
}
