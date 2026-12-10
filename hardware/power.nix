{ ... }:
{
  # power menu backends: profiles, and batteries (laptop.nix adds the
  # charge limit)
  services.power-profiles-daemon.enable = true;
  services.upower.enable = true;
}
