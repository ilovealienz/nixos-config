# nxautostart: apps started at login on this machine (~/.config/autostart),
# each after its own delay. Without APP, add, delay and rm pick in fuzzel.
# APP is its .desktop name (io.github.nolight132.sonora, signal); part of one lists matches.
dir="${XDG_CONFIG_HOME:-$HOME/.config}/autostart"
delays=(0 5 10 15 20 30)

usage() {
  echo "usage: nx autostart                    list them"
  echo "       nx autostart add [APP [SECS]]   start APP at login, SECS after (default 5)"
  echo "       nx autostart delay [APP [SECS]] change its delay"
  echo "       nx autostart rm [APP]           stop starting it"
  exit 1
}

data_dirs() {
  printf '%s\n' "${XDG_DATA_HOME:-$HOME/.local/share}"
  tr : '\n' <<< "${XDG_DATA_DIRS:-/usr/share}"
}

# the app's .desktop file, the user's own first
find_app() {
  local d
  while IFS= read -r d; do
    if [ -f "$d/applications/$1.desktop" ]; then
      echo "$d/applications/$1.desktop"
      return
    fi
  done < <(data_dirs)
  return 1
}

# .desktop names containing $1, any case
matches() {
  local d
  while IFS= read -r d; do
    if [ -d "$d/applications" ]; then ls "$d/applications"; fi
  done < <(data_dirs) | grep -i -- "$1" | sed -n 's/\.desktop$//p' | sort -u || true
}

# a .desktop file's Name, or nothing if the launcher hides it
app_name() {
  awk '/^\[/ { s = ($0 == "[Desktop Entry]") }
       s && /^Name=/ && n == "" { n = substr($0, 6) }
       s && /^(NoDisplay|Hidden)=true$/ { h = 1 }
       END { if (n != "" && !h) print n }' "$1"
}

# name<TAB>id of every app the launcher shows, by name
apps() {
  local d f id n
  local -A seen=()
  while IFS= read -r d; do
    for f in "$d"/applications/*.desktop; do
      [ -f "$f" ] || continue
      id=$(basename "$f" .desktop)
      [ -z "${seen[$id]:-}" ] || continue
      seen[$id]=1
      n=$(app_name "$f")
      if [ -n "$n" ]; then printf '%s\t%s\n' "$n" "$id"; fi
    done
  done < <(data_dirs) | sort -f
}

# fuzzel over the lines given: the picked index; fails if none
pick() {
  local prompt=$1 i
  shift
  i=$(printf '%s\n' "$@" | fuzzel --dmenu --index --prompt "$prompt" --width 40 \
        --lines "$(( $# < 15 ? $# : 15 ))") || return 1
  [[ $i =~ ^[0-9]+$ ]] && [ "$i" -lt $# ] || return 1
  echo "$i"
}

pick_delay() {
  local i
  i=$(pick "$1 after: " "${delays[@]/%/ s}") || return 1
  echo "${delays[$i]}"
}

# an app in the autostart folder, picked
pick_added() {
  local f id n d ids=() rows=() i
  shopt -s nullglob
  for f in "$dir"/*.desktop; do
    id=$(basename "$f" .desktop)
    ids+=("$id")
    n=$(app_name "$f")
    d=$(sed -n 's/^X-GNOME-Autostart-Delay=//p' "$f" | head -1)
    rows+=("${n:-$id} (${d:-0} s)")
  done
  if [ ${#ids[@]} -eq 0 ]; then
    echo "nothing starts at login" >&2
    return 1
  fi
  i=$(pick "$1: " "${rows[@]}") || return 1
  echo "${ids[$i]}"
}

set_delay() {
  sed -i '/^X-GNOME-Autostart-Delay=/d; /^\[Desktop Entry\]$/a X-GNOME-Autostart-Delay='"$2" "$1"
}

secs() {
  [[ $1 =~ ^[0-9]+$ ]] || { echo "SECS must be a whole number"; exit 1; }
}

case "${1:-}" in
  "")
    shopt -s nullglob
    files=("$dir"/*.desktop)
    if [ ${#files[@]} -eq 0 ]; then
      echo "nothing starts at login (nx autostart add)"
      exit 0
    fi
    for f in "${files[@]}"; do
      delay=$(sed -n 's/^X-GNOME-Autostart-Delay=//p' "$f" | head -1)
      off=""
      if grep -qE '^(Hidden=true|X-GNOME-Autostart-enabled=false)$' "$f"; then off="  (off)"; fi
      printf '%-30s %3ss%s\n' "$(basename "$f" .desktop)" "${delay:-0}" "$off"
    done ;;
  add)
    app=${2:-}
    if [ -z "$app" ]; then
      rows=() names=() ids=()
      while IFS=$'\t' read -r n id; do
        if [ -f "$dir/$id.desktop" ]; then rows+=("● $n"); else rows+=("  $n"); fi
        names+=("$n")
        ids+=("$id")
      done < <(apps)
      i=$(pick "autostart: " "${rows[@]}") || exit 0
      app=${ids[$i]}
      delay=$(pick_delay "${names[$i]}") || exit 0
    else
      delay=${3:-5}
    fi
    secs "$delay"
    if ! src=$(find_app "$app"); then
      echo "no app called $app"
      m=$(matches "$app")
      if [ -n "$m" ]; then printf 'did you mean:\n%s\n' "$m"; fi
      exit 1
    fi
    mkdir -p "$dir"
    # a copy: the original is read-only in the store
    install -m 644 "$src" "$dir/$app.desktop"
    set_delay "$dir/$app.desktop" "$delay"
    echo "$app starts at login, after ${delay}s" ;;
  delay)
    app=${2:-}
    if [ -z "$app" ]; then app=$(pick_added "delay") || exit 0; fi
    [ -f "$dir/$app.desktop" ] || { echo "$app isn't started at login"; exit 1; }
    delay=${3:-}
    if [ -z "$delay" ]; then
      n=$(app_name "$dir/$app.desktop")
      delay=$(pick_delay "${n:-$app}") || exit 0
    fi
    secs "$delay"
    set_delay "$dir/$app.desktop" "$delay"
    echo "$app starts after ${delay}s" ;;
  rm)
    app=${2:-}
    if [ -z "$app" ]; then app=$(pick_added "stop starting") || exit 0; fi
    [ -f "$dir/$app.desktop" ] || { echo "$app isn't started at login"; exit 1; }
    rm "$dir/$app.desktop"
    echo "$app no longer starts at login" ;;
  *) usage ;;
esac
