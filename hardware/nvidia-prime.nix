# NVIDIA laptops with an Intel or AMD iGPU: the iGPU drives the screens,
# programs run on the NVIDIA card on request. The host sets
# hardware.nvidia.prime.nvidiaBusId and intelBusId or amdgpuBusId, and
# powerManagement.finegrained on Turing and newer
{ ... }:
{
  imports = [ ./nvidia.nix ];
  hardware.nvidia.prime.offload = {
    enable = true;
    # nvidia-offload <program>
    enableOffloadCmd = true;
  };
}
