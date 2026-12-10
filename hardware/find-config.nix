# A host's hardware config, given its folder: its own, else the one at the
# top of /etc/nixos (until that machine has moved it into its folder), else
# the eval stub
dir:
if builtins.pathExists (dir + "/hardware-configuration.nix") then dir + "/hardware-configuration.nix"
else if builtins.pathExists ../hardware-configuration.nix then ../hardware-configuration.nix
else ./eval-stub.nix
