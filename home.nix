{ pkgs, ... }:
{
  imports = [
    ./home/shell.nix
    ./home/nx.nix
    ./home/autostart.nix
    ./home/fastfetch.nix
    ./home/local-apps.nix
    ./home/mime.nix
    ./home/vesktop-rpc.nix
    ./home/secrets.nix
    ./home/git.nix
    ./home/mpv.nix
    ./home/brave.nix
    ./desktop/home.nix
  ];

  home.username = "pc";
  home.homeDirectory = "/home/pc";
  home.stateVersion = "26.05";
  home.packages = [ pkgs.sshfs ];
}
