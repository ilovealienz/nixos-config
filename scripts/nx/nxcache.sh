# nxcache: upload the packages built from this repo's pkgs/ to
# ilovealienz.cachix.org, so the other hosts download them instead of
# compiling. Needs the token from cachix authtoken (pc only)
if [ ! -f ~/.config/cachix/cachix.dhall ]; then
  echo "nxcache: no cachix token here (nix run nixpkgs#cachix -- authtoken <token>)" >&2
  exit 1
fi

# the pnames of the Rust and Go builds; add new ones here
own='msqu-ui|nx|nxedit|nxgs|nxshortcuts|sway-helpers|theme-edit|tray-toggle|veyamoox|window-picker'

paths=$(nix-store -qR "$(readlink -f /run/current-system)" |
  grep -E "^/nix/store/[a-z0-9]{32}-($own)-[0-9]" || true)
if [ -z "$paths" ]; then
  echo "nxcache: none of your packages are in this system" >&2
  exit 1
fi
# cachix from nixpkgs when needed, so it isn't on every host
nix run nixpkgs#cachix -- push ilovealienz <<<"$paths"
