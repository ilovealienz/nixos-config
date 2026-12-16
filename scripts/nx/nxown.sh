# nxown: /etc/nixos back to you where sudo wrote it (a patch, the bootstrap),
# so git and nix can run as you; asks for sudo only then
nixos=/etc/nixos
me=$(id -un)
if [ -n "$(find "$nixos" ! -user "$me" -print -quit 2>/dev/null)" ]; then
  sudo find "$nixos" ! -user "$me" -exec chown -h "$me:$(id -gn)" {} +
fi
