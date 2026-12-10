# NVIDIA graphics. The host sets hardware.nvidia.open, and branch for
# cards the production driver dropped (Maxwell to Volta: "legacy_580")
{ ... }:
{
  services.xserver.videoDrivers = [ "nvidia" ];
  hardware.nvidia = {
    modesetting.enable = true;
    # keeps VRAM across suspend
    powerManagement.enable = true;
    # the settings GUI mostly needs X11
    nvidiaSettings = false;
  };
}
