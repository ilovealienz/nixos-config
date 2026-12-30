# mpv's config is its own repo, cloned or updated on rebuild (mpv itself: programs/media.nix)
{ pkgs, lib, ... }:
let
  fetch = pkgs.writeShellApplication {
    name = "mpv-config-fetch";
    runtimeInputs = [ pkgs.git pkgs.coreutils ];
    text = ''
      dest="$HOME/.config/mpv"
      if [ -d "$dest/.git" ]; then
        # fast-forward only, so local edits are never overwritten
        exec timeout 60 git -C "$dest" pull -q --ff-only
      fi
      mkdir -p "$HOME/.config"
      tmp=$(mktemp -d "$HOME/.config/.mpv-clone.XXXXXX")
      trap 'rm -rf "$tmp"' EXIT
      timeout 60 git clone -q https://github.com/ilovealienz/my-mpv-config "$tmp/mpv"
      if [ -e "$dest" ]; then
        # a folder made before the clone: keep its files, add the repo's
        cp -a --update=none "$tmp/mpv/." "$dest/"
      else
        mv "$tmp/mpv" "$dest"
      fi
    '';
  };
in
{
  home.activation.mpvConfig = lib.hm.dag.entryAfter ["writeBoundary"] ''
    # offline or local changes in the way: skipped, retried next rebuild
    run ${lib.getExe fetch} || echo "mpv config: not cloned or updated, the next rebuild tries again" >&2
  '';
}
