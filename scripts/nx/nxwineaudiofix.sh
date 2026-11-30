# nxwineaudiofix [bottle]: shows a Bottles bottle's Wine audio driver and
# offers to switch between PulseAudio (Wine's default) and ALSA
base=$HOME/.var/app/com.usebottles.bottles/data/bottles
bottle=${1:-}
if [ -z "$bottle" ]; then
  echo "bottles:"
  for d in "$base"/bottles/*/; do
    if [ -f "$d/bottle.yml" ]; then echo "  $(basename "$d")"; fi
  done
  read -rp "bottle: " bottle
fi
dir=$base/bottles/$bottle
if [ -z "$bottle" ] || [ ! -f "$dir/bottle.yml" ]; then
  echo "no bottle called '$bottle'" >&2
  exit 1
fi

runner=$(sed -n 's/^Runner: *//p' "$dir/bottle.yml" | head -n 1 | tr -d "\"'")
wine=$base/runners/$runner/bin/wine
if [ ! -x "$wine" ]; then
  echo "runner '$runner' not found in $base/runners" >&2
  exit 1
fi

reg() {
  # shellcheck disable=SC2016 # expanded by the bash inside the flatpak
  flatpak run --env=WINEPREFIX="$dir" --env=WINEDEBUG=-all --command=bash \
    com.usebottles.bottles -c '"$0" reg "$@"' "$wine" "$@" 2>/dev/null
}

key='HKCU\Software\Wine\Drivers'
current=$(reg query "$key" /v Audio | sed -n 's/^ *Audio *REG_SZ *//p' | tr -d '\r') || true

if [ "$current" = alsa ]; then
  read -rp "$bottle uses ALSA. Switch to PulseAudio (Wine's default)? [y/N] " ok
  [[ $ok == [yY]* ]] || exit 0
  reg delete "$key" /v Audio /f >/dev/null
  echo "$bottle: PulseAudio (restart the app if it's open)"
else
  name=${current:-"PulseAudio (Wine's default)"}
  read -rp "$bottle uses $name. Switch to ALSA? [y/N] " ok
  [[ $ok == [yY]* ]] || exit 0
  reg add "$key" /v Audio /d alsa /f >/dev/null
  echo "$bottle: ALSA (restart the app if it's open)"
fi
