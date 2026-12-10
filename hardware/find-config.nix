# A host's hardware config, given its folder: its own, else the eval stub
dir:
if builtins.pathExists (dir + "/hardware-configuration.nix") then dir + "/hardware-configuration.nix"
else ./eval-stub.nix
