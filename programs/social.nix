{ pkgs, ... }:

{
  environment.systemPackages = with pkgs; [
    signal-desktop
    telegram-desktop
    ferdium
  ];
}
