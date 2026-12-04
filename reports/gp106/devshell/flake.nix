{
  # Scratch devshell for building nvdriver against the running ciel kernel.
  # Pinned to the host's nixpkgs revision so kernel.dev matches the booted kernel.
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/2786a2a72088ecf32aea5b3ec52099e6a7cff78f";
    rust-overlay = { url = "github:oxalica/rust-overlay"; inputs.nixpkgs.follows = "nixpkgs"; };
  };
  outputs = { nixpkgs, rust-overlay, ... }: let
    pkgs = nixpkgs.legacyPackages.x86_64-linux;
    rustBin = rust-overlay.lib.mkRustBin {} pkgs;
    kernel = pkgs.linuxPackages_zen.kernel;
  in {
    packages.x86_64-linux.kdev = kernel.dev;
    devShells.x86_64-linux.default = pkgs.mkShell {
      packages = [
        (rustBin.stable."1.100.0".minimal.override { extensions = [ "rustfmt" "clippy" ]; targets = [ "x86_64-unknown-none" ]; })
        (pkgs.python3.withPackages (ps: [ ps.unicorn ps.pyelftools ])) pkgs.kmod pkgs.elfutils pkgs.pahole pkgs.gnumake pkgs.bc pkgs.binutils pkgs.git pkgs.pciutils pkgs.pkgsStatic.busybox pkgs.cpio pkgs.gzip pkgs.zstd pkgs.qemu_kvm
      ] ++ kernel.moduleBuildDependencies;
      nativeBuildInputs = [ kernel.stdenv.cc ];
      CARGO = "cargo";
      # static libc only after the dynamic one, so only `gcc -static` (guest_build) reaches libc.a
      NIX_LDFLAGS_AFTER = "-L${pkgs.glibc.static}/lib";
      NV_RS_VMLINUZ = "/run/booted-system/kernel";
      BUSYBOX = "${pkgs.pkgsStatic.busybox}/bin/busybox";
      KERNEL_UNAME = kernel.modDirVersion;
      SYSSRC = "${kernel.dev}/lib/modules/${kernel.modDirVersion}/source";
      SYSOUT = "${kernel.dev}/lib/modules/${kernel.modDirVersion}/build";
    };
  };
}
