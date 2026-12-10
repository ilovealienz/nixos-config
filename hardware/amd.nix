# AMD graphics: mesa (graphics.nix) already covers it, including video
# acceleration. amdgpu stays out of the initrd: its firmware adds ~28MB to
# every initrd on /boot
{ ... }:
{
}
