# Intel graphics
{ pkgs, ... }:
{
  # video acceleration: iHD (Broadwell and newer), i965 (older)
  hardware.graphics.extraPackages = [ pkgs.intel-media-driver pkgs.intel-vaapi-driver ];
}
