# nxcheck: evaluate every host the way a rebuild would, without building
flake=/etc/nixos

untracked=$(git -C "$flake" ls-files --others --exclude-standard || true)
if [ -n "$untracked" ]; then
  echo "nxcheck: not seen until staged (git add):"
  printf '%s\n' "$untracked" | sed 's/^/  /'
fi

hosts=()
read -ra hosts < <(nix eval --raw "$flake#nixosConfigurations" \
  --apply 'c: builtins.concatStringsSep " " (builtins.attrNames c)' 2>/dev/null; echo) || true
if [ "${#hosts[@]}" -eq 0 ]; then
  echo "nxcheck: the flake itself doesn't evaluate:"
  nix eval "$flake#nixosConfigurations" --apply builtins.attrNames 2>&1 | tail -20 || true
  exit 1
fi

# as many hosts at once as free memory allows (each takes up to ~1.5 GB)
jobs=$(awk '/^MemAvailable:/ { print int($2 / 1500000) }' /proc/meminfo)
[ "${jobs:-0}" -ge 1 ] || jobs=1

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
running=0
for h in "${hosts[@]}"; do
  if [ "$running" -ge "$jobs" ]; then
    wait -n || true
    running=$((running - 1))
  fi
  (
    rc=0
    nix eval --raw "$flake#nixosConfigurations.$h.config.system.build.toplevel.drvPath" \
      >/dev/null 2>"$tmp/$h.err" || rc=$?
    echo "$rc" >"$tmp/$h.rc"
  ) &
  running=$((running + 1))
done
wait

fail=0
for h in "${hosts[@]}"; do
  # what nix said besides its dirty-tree, busy-cache and fetch-lock notes:
  # the error, or warnings
  said=$({ grep -Ev "^warning: Git tree|^error \(ignored\): SQLite database .* is busy|^waiting for another Nix process to finish fetching input" "$tmp/$h.err" || true; } |
    tail -20 | sed 's/^/  /')
  if [ "$(cat "$tmp/$h.rc")" = 0 ]; then
    echo "✓ $h"
  else
    echo "✗ $h"
    fail=1
  fi
  if [ -n "$said" ]; then printf '%s\n' "$said"; fi
done
exit "$fail"
