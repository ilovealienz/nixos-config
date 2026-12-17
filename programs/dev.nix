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

  # Claude: the desktop user can use the TPM (/dev/tpmrm0), where it keeps
  # the device key cloud sessions need for screen and input. Its local VM
  # needs no setting: /dev/kvm and /dev/vhost-vsock are open to all
  programs.claude-desktop-extra.tpmAccess.enable = true;
}
