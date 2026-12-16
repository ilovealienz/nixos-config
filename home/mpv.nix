# mpv's config is its own repo, cloned once (mpv itself: programs/media.nix)
{ pkgs, lib, ... }:
{
  home.activation.mpvConfig = lib.hm.dag.entryAfter ["writeBoundary"] ''
    # offline: skipped, retried next rebuild
    if [ ! -d "$HOME/.config/mpv" ]; then
      run ${pkgs.git}/bin/git clone https://github.com/ilovealienz/my-mpv-config "$HOME/.config/mpv" \
        || echo "mpv config: not cloned (offline?), the next rebuild tries again" >&2
    fi
  '';
}
