{
  # Disposable NixOS VFIO guest for the GTX 1060 (GP106) on ciel.
  # Same nixpkgs revision and zen kernel as the host. OVMF runs the card's option ROM (POST)
  # after VFIO's bus reset; the guest boots directly into the kernel, runs one test service,
  # writes results to the 9p share /results, and powers off. Root is tmpfs: no state survives.
  #
  #   nix build .#stock-vm && LAB_RESULTS=<dir> ./result/bin/run-gp106-lab-vm   (see run.sh)
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/2786a2a72088ecf32aea5b3ec52099e6a7cff78f";

  outputs = { self, nixpkgs }: let
    system = "x86_64-linux";
    gpuHost = "0000:01:00.0";
    audioHost = "0000:01:00.1";

    guest = arm: nixpkgs.lib.nixosSystem {
      inherit system;
      modules = [
        "${nixpkgs}/nixos/modules/virtualisation/qemu-vm.nix"
        ({ config, pkgs, lib, ... }: let
          kp = config.boot.kernelPackages;
          # The release nvdriver reproduces (hashes from nvdriver PR #113, nix/nvidia-580.nix).
          stock = kp.nvidiaPackages.mkDriver {
            version = "580.178.04";
            sha256_64bit = "sha256-WXWobuRb/8tib1GuM9EWmxCBhqLqR61lHnLxP6S21vk=";
            openSha256 = "sha256-7eXEROG2rQK9+Ag26nG4jFPrnKeveVUQ0ugIAshJZPQ=";
            settingsSha256 = "sha256-KcrGHoR+ZMdsFyI4myU8/eVls2f8GkNSX/j2JnZndyM=";
            persistencedSha256 = "sha256-3Omj160wtWdKAZDzWt/m/cbUTQ9DMJ1rSxMrnIrKXiw=";
          };
          cuda = pkgs.cudaPackages_12;
          baseline = pkgs.stdenv.mkDerivation {
            name = "gp106-baseline";
            src = ./gp106_baseline.cu;
            dontUnpack = true;
            nativeBuildInputs = [ cuda.cuda_nvcc ];
            buildInputs = [ cuda.cuda_cudart ];
            buildPhase = "nvcc -O2 -gencode arch=compute_61,code=sm_61 -o gp106_baseline $src";
            installPhase = "install -Dm755 gp106_baseline $out/bin/gp106_baseline";
          };
          # LD_PRELOAD ioctl recorder (tools/ioctl_capture, docs/REPLAY_TESTING.md) and its CUDA workload.
          capture = pkgs.runCommandCC "nv-ioctl-capture" { } ''
            mkdir -p $out/lib $out/share
            $CC -shared -fPIC -O1 -o $out/lib/nv_ioctl_capture.so ${../../ioctl_capture/nv_ioctl_capture.c} -ldl
            cp ${../../ioctl_capture/cuda_basic.py} $out/share/cuda_basic.py
          '';
          labScript = pkgs.writeShellScript "gp106-lab" (builtins.readFile ./guest-test.sh);
        in {
          system.name = "gp106-lab";
          system.stateVersion = "26.11";
          nixpkgs.config.allowUnfree = true;
          # The trace arm needs CONFIG_MMIOTRACE, which no stock nixpkgs kernel enables; it gets its own
          # lab-only guest kernel. Every other arm keeps the host's zen kernel.
          boot.kernelPackages = if arm == "trace"
            then pkgs.linuxPackagesFor (pkgs.linux.override {
              structuredExtraConfig = with lib.kernel; { MMIOTRACE = yes; };
            })
            else pkgs.linuxPackages_zen;
          # The trace arm loads nvidia-modeset/nvidia-drm itself (with modeset=1) inside a traced phase;
          # stop them being auto-loaded together with nvidia.
          boot.blacklistedKernelModules = [ "nouveau" "nvidiafb" ]
            ++ lib.optionals (arm == "trace") [ "nvidia_drm" "nvidia_modeset" ];
          boot.extraModulePackages = lib.optional (arm == "stock" || arm == "trace") stock.mod;
          boot.kernelParams = [ "console=ttyS0,115200" "panic=10" "oops=panic" ];
          networking.hostName = "gp106-lab";
          networking.firewall.enable = false;
          documentation.enable = false;
          services.getty.autologinUser = lib.mkForce null;

          virtualisation = {
            memorySize = 6144;
            cores = 4;
            graphics = false;
            diskImage = null;
            useEFIBoot = true;
            sharedDirectories = {
              results = { source = "$LAB_RESULTS"; target = "/results"; writable = true; };
            } // lib.optionalAttrs (arm == "rust" || arm == "stress") {
              # kernel-open/ of the nvdriver tree under test (nvidia_rs.ko built for this kernel).
              nvdriver = { source = "$LAB_NVDRIVER"; target = "/nvdriver"; };
              # nvidia-rs/580.178.04/*.fw packs extracted from the 580 package (tools/extract_gv100_firmware.py).
              labfw = { source = "$LAB_FIRMWARE"; target = "/labfw"; };
            };
            qemu.options = lib.optionals (arm == "trace") [ "-vga none" ] ++ [
              "-device pcie-root-port,id=gpurp,chassis=1,slot=1"
              "-device vfio-pci,host=${gpuHost},bus=gpurp,addr=00.0,multifunction=on"
              "-device vfio-pci,host=${audioHost},bus=gpurp,addr=00.1"
            ];
          };

          # The stock 580.178.04 userspace serves both arms; only the stock arm gets its kernel module.
          # nvdriver requests the signed GP106 images (acr/gr/sec2/nvdec) through the firmware loader.
          hardware.firmware = [ pkgs.linux-firmware ];
          environment.systemPackages = [ pkgs.pciutils pkgs.nvidia-modprobe baseline stock.bin ];

          systemd.services.gp106-lab = {
            wantedBy = [ "multi-user.target" ];
            after = [ "multi-user.target" "local-fs.target" ];
            path = [ pkgs.pciutils pkgs.kmod pkgs.coreutils pkgs.gnugrep pkgs.gawk pkgs.util-linux pkgs.nvidia-modprobe baseline stock.bin pkgs.python3 ];
            environment = {
              LAB_ARM = arm;
              LAB_MODPARAMS = "";
              NV_LIB = "${stock}/lib";
              NV_CAPTURE_SO = "${capture}/lib/nv_ioctl_capture.so";
              NV_CAPTURE_CUDA = "${capture}/share/cuda_basic.py";
            };
            serviceConfig = { Type = "oneshot"; StandardOutput = "journal+console"; StandardError = "journal+console"; };
            script = ''
              ${labScript} || echo "LAB_SCRIPT_EXIT $?"
              sync
              systemctl poweroff --no-block
            '';
          };
        })
      ];
    };
  in {
    nixosConfigurations.stock = guest "stock";
    nixosConfigurations.rust = guest "rust";
    nixosConfigurations.stress = guest "stress";
    # Stock 580.178.04 under in-guest mmiotrace (approved by the user on 2026-12-05).
    nixosConfigurations.trace = guest "trace";
    packages.${system} = {
      stock-vm = self.nixosConfigurations.stock.config.system.build.vm;
      rust-vm = self.nixosConfigurations.rust.config.system.build.vm;
      stress-vm = self.nixosConfigurations.stress.config.system.build.vm;
      trace-vm = self.nixosConfigurations.trace.config.system.build.vm;
    };
  };
}
