# Laptops: the battery charge limit
{ ... }:
{
  # charge limit (toggled in the power menu): charge below 85%, stop at 90%
  services.udev.extraHwdb = ''
    battery:*:*:dmi:*
     CHARGE_LIMIT=85,90
  '';
  # on by default (first boot only; the menu's choice sticks)
  systemd.tmpfiles.rules = [
    "f /var/lib/upower/charging-threshold-status 0640 root root - 1"
  ];
}
