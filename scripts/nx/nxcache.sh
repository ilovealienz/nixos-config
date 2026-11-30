# nxcache: upload this machine's own builds (whatever cache.nixos.org
# doesn't have) to ilovealienz.cachix.org, so the other hosts download them
# instead of building. Needs the token from cachix authtoken (pc only)
if [ ! -f ~/.config/cachix/cachix.dhall ]; then
  echo "nxcache: no cachix token here (nix run nixpkgs#cachix -- authtoken <token>)" >&2
  exit 1
fi

# prebuilt downloads that cache.nixos.org doesn't keep: each host fetches
# them as fast as the cache would, so they (and what refers to them) stay out
skip='brave|librewolf-bin-unwrapped|ferdium|spotifast'

sys=$(readlink -f /run/current-system)
all=$(nix-store -qR "$sys" | sort)
big=$(grep -E "^/nix/store/[a-z0-9]{32}-($skip)-[0-9]" <<<"$all" || true)
if [ -n "$big" ]; then
  # shellcheck disable=SC2086 # one path per word
  out=$(nix-store -q --referrers-closure $big | sort -u)
  paths=$(comm -23 <(echo "$all") <(echo "$out"))
else
  paths=$all
fi
# cachix from nixpkgs when needed, so it isn't on every host
nix run nixpkgs#cachix -- push ilovealienz <<<"$paths"
