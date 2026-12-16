# nxnewhost: make a machine running the generic host a host of its own.
# Detects its hardware, writes hosts/<name>/ (default.nix, its hardware
# config, monitors.nix from what sway shows), checks every host, switches
# to it, and packs the folder for sending to a machine that can push.
#   nxnewhost <name>            write, check and switch
#   nxnewhost --dry [<name>]    only print what it found and would write
#   nxnewhost --import <file>   add a packed host folder to this repo
nixos=/etc/nixos
# tests point these at saved data instead of this machine's
sys=${NXNEWHOST_SYS:-/sys}
lspci_dump=${NXNEWHOST_LSPCI:-}
outputs_json=${NXNEWHOST_OUTPUTS:-}
lsblk_json=${NXNEWHOST_LSBLK:-}

die() { echo "nxnewhost: $*" >&2; exit 1; }
# with --dry, a problem is printed with the rest instead of stopping
problem=""
stop() { if [ "$dry" = yes ]; then problem=$*; else die "$*"; fi; }
dry=no
usage() { die "usage: nxnewhost <name> | --dry [<name>] | --import <file>"; }

valid_name() {
  [[ "$1" =~ ^[a-z][a-z0-9-]{0,62}$ ]] && [ "$1" != generic ]
}

# display controllers: address, vendor id, chip code (GP, TU...), name
# with its vendor:device id
gpus() {
  if [ -n "$lspci_dump" ]; then lspci -F "$lspci_dump" -Dmmnn; else lspci -Dmmnn; fi |
    awk -F'"' '$2 ~ /\[03[0-9a-f][0-9a-f]\]$/ {
      addr = $1; sub(/ +$/, "", addr)
      v = $4; sub(/.*\[/, "", v); sub(/\].*/, "", v)
      id = $6; sub(/.*\[/, "", id); sub(/\].*/, "", id)
      d = $6; sub(/ \[[0-9a-f]+\]$/, "", d)
      chip = "-"; if (d ~ /^[A-Z][A-Z][0-9]+/) chip = substr(d, 1, 2)
      printf "%s\t%s\t%s\t%s [%s:%s]\n", addr, v, chip, d, v, id
    }'
}

# 0000:01:00.0 -> PCI:1@0:0:0 (decimal, as hardware.nvidia.prime wants)
bus_id() {
  local dom bus dev fn
  IFS=':.' read -r dom bus dev fn <<<"$1"
  printf 'PCI:%d@%d:%d:%d' "0x$bus" "0x$dom" "0x$dev" "0x$fn"
}

read_sys() { cat "$sys/$1" 2>/dev/null || true; }

# a battery that isn't a mouse's or headset's (those are scope Device),
# weighed against the chassis type
is_laptop() {
  local battery=no p
  for p in "$sys"/class/power_supply/*; do
    [ "$(cat "$p/type" 2>/dev/null)" = Battery ] || continue
    [ "$(cat "$p/scope" 2>/dev/null)" = Device ] && continue
    battery=yes
  done
  case "$(read_sys class/dmi/id/chassis_type)" in
    8 | 9 | 10 | 11 | 14 | 30 | 31 | 32) return 0 ;;
    3 | 4 | 5 | 6 | 7 | 13 | 15 | 16 | 17 | 23 | 24 | 35 | 36) return 1 ;;
    *) [ "$battery" = yes ] ;;
  esac
}

model() {
  local v f n
  v=$(read_sys class/dmi/id/sys_vendor)
  f=$(read_sys class/dmi/id/product_family)
  n=$(read_sys class/dmi/id/product_name)
  echo "$v $f${n:+ ($n)}" | sed 's/  */ /g; s/^ //; s/ $//'
}

# labelled filesystems not mounted anywhere: "label<TAB>fstype"
spare_disks() {
  if [ -n "$lsblk_json" ]; then cat "$lsblk_json"; else lsblk -J -o NAME,LABEL,FSTYPE,MOUNTPOINTS; fi |
    jq -r '[.blockdevices[] | .. | objects | select(.label != null and .fstype != null
      and .fstype != "swap" and ([.mountpoints[]? | select(. != null)] | length) == 0)]
      | .[] | "\(.label)\t\(.fstype)"'
}

outputs() {
  if [ -n "$outputs_json" ]; then cat "$outputs_json"; else swaymsg -r -t get_outputs; fi
}

monitors_nix() {
  local name=$1 key mode pos scale transform i
  local -a keys=() lines=()
  # the main (focused) screen first, then left to right: how sway knows it
  # (make, model and serial when that's unique and plain, else the port),
  # mode, position from 0 0, scale, rotation
  while IFS=$'\t' read -r key mode pos scale transform; do
    keys+=("$key")
    lines+=("        \"$key\" = { mode = \"$mode\"; position = \"$pos\"; scale = \"$scale\";${transform:+ transform = \"$transform\";} };")
  done < <(outputs | jq -r '
    [.[] | select(.active)] as $o
    | ($o | map(.rect.x) | min) as $x0 | ($o | map(.rect.y) | min) as $y0
    | [$o[] | "\(.make) \(.model) \(.serial)"] as $ids
    | $o | sort_by((if .focused then 0 else 1 end), .rect.x, .rect.y) | .[]
    | "\(.make) \(.model) \(.serial)" as $id
    | (if ([$ids[] | select(. == $id)] | length) == 1
          and ($id | test("^Unknown Unknown|[\"'"'"'\\\\$]") | not)
       then $id else .name end) as $key
    | [$key,
       "\(.current_mode.width)x\(.current_mode.height)"
         + (if .current_mode.refresh > 0 then "@\(.current_mode.refresh / 1000)Hz" else "" end),
       "\(.rect.x - $x0) \(.rect.y - $y0)", "\(.scale)",
       (if .transform != "normal" then .transform else "" end)]
    | @tsv')

  echo "# imported by hosts/$name/default.nix"
  echo "{ ... }:"
  echo "{"
  echo "  wayland.windowManager.sway = {"
  echo "    config = {"
  echo "      # by make, model and serial where that's unique: cable order doesn't matter"
  echo "      output = {"
  [ ${#lines[@]} -eq 0 ] || printf '%s\n' "${lines[@]}"
  echo "      };"
  if [ ${#keys[@]} -gt 1 ]; then
    echo "      workspaceOutputAssign = ["
    for i in "${!keys[@]}"; do
      echo "        { workspace = \"$((i + 1))\"; output = \"${keys[i]}\"; }"
    done
    echo "      ];"
  fi
  echo "    };"
  if [ ${#keys[@]} -gt 1 ]; then
    local focus=""
    # the main screen last, so it ends up focused
    for ((i = ${#keys[@]} - 1; i >= 0; i--)); do
      focus+="${focus:+; }focus output \"${keys[i]}\"; workspace $((i + 1))"
    done
    echo ""
    echo "    extraConfig = ''"
    echo "      # each screen starts on its own workspace"
    echo "      exec swaymsg '$focus'"
    echo "    '';"
  fi
  echo "  };"
  echo "}"
}

# works out the host from the hardware: sets the globals below, or stops
detect() {
  imports=("(import ../../hardware/find-config.nix ./.)")
  settings=()
  summary=()
  local intel="" amd="" nvidia="" chip="" nvname="" addr ven c d
  while IFS=$'\t' read -r addr ven c d; do
    case "$ven" in
      8086) [ -n "$intel" ] || intel=$addr ;;
      1002) [ -n "$amd" ] || amd=$addr ;;
      10de) if [ -z "$nvidia" ]; then nvidia=$addr chip=$c nvname=$d; fi ;;
    esac
    summary+=("gpu: $d ($addr)")
  done < <(gpus)

  laptop=no
  if is_laptop; then
    laptop=yes
    imports+=("../../hardware/laptop.nix")
  fi
  summary+=("laptop: $laptop (chassis type $(read_sys class/dmi/id/chassis_type))")
  [ -n "$intel" ] && imports+=("../../hardware/intel.nix")
  [ -n "$amd" ] && imports+=("../../hardware/amd.nix")

  nvidia_used=no
  if [ -n "$nvidia" ]; then
    nvidia_used=yes
    local igpu=${intel:-$amd} open
    case "$chip" in
      TU | GA | AD | GB) open=true ;;
      GM | GP | GV) open=false ;;
      GK | GF | GT | NV)
        stop "$nvname: Kepler and older have no NVIDIA driver that runs sway (470 has no GBM); nouveau is the only option"
        return ;;
      -)
        stop "lspci doesn't name the chip of $nvname (pci.ids too old?); sort the host out by hand (nxnewhost --dry shows what it found)"
        return ;;
      *)
        stop "$nvname: chip $chip isn't in nxnewhost's table; sort the host out by hand (nxnewhost --dry shows what it found)"
        return ;;
    esac
    if [ "$laptop" = yes ] && [ -n "$igpu" ]; then
      imports+=("../../hardware/nvidia-prime.nix")
      settings+=("hardware.nvidia.open = $open;")
      [ "$open" = false ] && settings+=("hardware.nvidia.branch = \"legacy_580\";")
      if [ -n "$intel" ]; then
        settings+=("hardware.nvidia.prime.intelBusId = \"$(bus_id "$intel")\";")
      else
        settings+=("hardware.nvidia.prime.amdgpuBusId = \"$(bus_id "$amd")\";")
      fi
      settings+=("hardware.nvidia.prime.nvidiaBusId = \"$(bus_id "$nvidia")\";")
      if [ "$open" = true ]; then
        settings+=("# powers the NVIDIA card off when idle; turn off if /proc/driver/nvidia/gpus/*/power")
        settings+=("# doesn't show Runtime D3 enabled")
        settings+=("hardware.nvidia.powerManagement.finegrained = true;")
      fi
      summary+=("nvidia: $nvname, PRIME offload with the iGPU (nvidia-offload <program>)")
    else
      imports+=("../../hardware/nvidia.nix")
      settings+=("hardware.nvidia.open = $open;")
      [ "$open" = false ] && settings+=("hardware.nvidia.branch = \"legacy_580\";")
      summary+=("nvidia: $nvname")
    fi
    if [ "$open" = true ]; then
      summary+=("driver: production, open module")
    else
      summary+=("driver: legacy_580, closed module")
    fi
  fi
}

default_nix() {
  local name=$1 m i s label fstype
  m=$(model)
  echo "# $name${m:+: $m}. Written by nxnewhost"
  echo "{ ... }:"
  echo "{"
  echo "  imports = ["
  for i in "${imports[@]}"; do echo "    $i"; done
  echo "  ];"
  if [ "${#settings[@]}" -gt 0 ]; then
    echo
    for s in "${settings[@]}"; do echo "  $s"; done
  fi
  echo
  echo "  home-manager.users.pc.imports = [ ./monitors.nix ];"
  if [ -n "$m" ] && [ "$laptop" = yes ]; then
    echo
    echo "  # nixos-hardware may have a module for this model: $m"
  fi
  local first=yes
  while IFS=$'\t' read -r label fstype; do
    [ -n "$label" ] || continue
    if [ "$first" = yes ]; then
      echo
      echo "  # other disks, not mounted:"
      first=no
    fi
    if [[ "$label" =~ ^[A-Za-z0-9._-]+$ ]]; then
      echo "  # fileSystems.\"/mnt/$label\" = { device = \"/dev/disk/by-label/$label\"; fsType = \"auto\"; options = [ \"nosuid\" \"nodev\" \"nofail\" \"x-gvfs-show\" ]; };"
    else
      echo "  # \"$label\" ($fstype): mount it by UUID (lsblk -f), the label needs escaping"
    fi
  done < <(spare_disks)
  echo "}"
}

import_host() {
  local file=$1 name="" entry n list types
  [ -f "$file" ] || die "no file $file"
  list=$(tar -tzf "$file") || die "$file isn't a packed host folder"
  types=$(tar -tvzf "$file" | cut -c1 | sort -u | tr -d '\n')
  while IFS= read -r entry; do
    [[ "$entry" =~ ^hosts/([a-z0-9-]+)/((default|hardware-configuration|monitors)\.nix)?$ ]] ||
      die "$file holds $entry, not just a host folder"
    n=${BASH_REMATCH[1]}
    [ -z "$name" ] || [ "$name" = "$n" ] || die "$file holds more than one host"
    name=$n
  done <<<"$list"
  valid_name "$name" || die "bad host name '$name' in $file"
  # files and folders only, no links
  [[ "$types" =~ ^[-d]+$ ]] || die "$file holds a link or special file"
  [ ! -e "$nixos/hosts/$name" ] || die "hosts/$name is already here"
  for n in default.nix hardware-configuration.nix monitors.nix; do
    grep -qx "hosts/$name/$n" <<<"$list" || die "$file has no hosts/$name/$n"
  done
  sudo tar -xzf "$file" -C "$nixos" --no-same-owner --no-same-permissions "hosts/$name"
  sudo chown -R "$(id -un):$(id -gn)" "$nixos/hosts/$name"
  sudo git -C "$nixos" add "hosts/$name"
  echo "nxnewhost: added hosts/$name"
  nxcheck || die "nxcheck failed: fix hosts/$name, or remove it"
  echo "nxnewhost: push it with nxpush"
}

[ "$(id -u)" -ne 0 ] || die "run it as your user; it uses sudo itself"

case "${1:-}" in
  --import)
    [ $# -eq 2 ] || usage
    import_host "$2"
    exit 0
    ;;
  --dry)
    [ $# -le 2 ] || usage
    name=${2:-'<name>'}
    dry=yes
    detect
    printf '%s\n' "${summary[@]}"
    printf 'model: %s\n' "$(model)"
    if [ -n "$problem" ]; then
      echo "problem: $problem"
      exit 1
    fi
    echo
    echo "== hosts/$name/default.nix"
    default_nix "$name"
    echo
    echo "== hosts/$name/monitors.nix"
    if [ -n "${SWAYSOCK:-}$outputs_json" ]; then monitors_nix "$name"; else echo "(no sway session)"; fi
    exit 0
    ;;
  -* | "") usage ;;
esac

[ $# -eq 1 ] || usage
name=$1
valid_name "$name" || die "'$name': use lowercase letters, digits and -, starting with a letter (not generic)"
[ "$(hostname)" = generic ] || die "this machine is '$(hostname)', not the generic host"
[ ! -e "$nixos/hosts/$name" ] || die "hosts/$name already exists"
[ -n "${SWAYSOCK:-}" ] || die "run it in sway, so the screens can be saved as they are"

detect
printf '%s\n' "${summary[@]}"

dir=$nixos/hosts/$name
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
default_nix "$name" >"$tmp/default.nix"
monitors_nix "$name" >"$tmp/monitors.nix"
sudo nixos-generate-config --show-hardware-config | tee "$tmp/hardware-configuration.nix" >/dev/null
sudo install -d "$dir"
sudo install -m 644 "$tmp/default.nix" "$tmp/monitors.nix" "$tmp/hardware-configuration.nix" "$dir/"
sudo chown -R "$(id -un):$(id -gn)" "$dir"
sudo git -C "$nixos" add "hosts/$name"
echo "nxnewhost: wrote hosts/$name"

nxcheck || die "nxcheck failed. Fix hosts/$name and switch with: nh os switch $nixos -H $name
  or remove it (sudo git -C $nixos rm -rqf hosts/$name) and run nxnewhost again"
NH_SHOW_ACTIVATION_LOGS=1 nh os switch "$nixos" -H "$name"

# this machine no longer uses the generic host's hardware config
sudo git -C "$nixos" rm -q --cached --ignore-unmatch hosts/generic/hardware-configuration.nix
sudo rm -f "$nixos/hosts/generic/hardware-configuration.nix"

tar -czf "$HOME/$name-host.tar.gz" -C "$nixos" "hosts/$name"
echo
echo "nxnewhost: this machine is now '$name'. To share it:"
echo "  nxpush, or send ~/$name-host.tar.gz to a machine that can push"
echo "  and run nxnewhost --import <file> there"
if [ "$nvidia_used" = yes ]; then
  echo "Reboot to move from nouveau to the NVIDIA driver."
fi
