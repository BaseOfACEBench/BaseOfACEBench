# Host-side tooling: the package proxy and the local VM launcher.
# `images` holds one agent image per system.
{ pkgs, ace, nixpkgsRev, images }:
let
  inherit (pkgs) lib;

  # Every package built for the pinned nixpkgs release. After updating
  # flake.lock, take the new name from https://channels.nixos.org/nixos-26.11
  release = "nixos-26.11.3221.1fbe61b5b277";
  storePaths = pkgs.fetchurl {
    url = "https://releases.nixos.org/nixos/26.11/${release}/store-paths.xz";
    hash = "sha256-UKt7NtKCEJvRfUCAqGY5QT7b5DBEqmL//s6IFetl5HQ=";
  };

  script = name: file: pkgs.writers.writePython3Bin name { doCheck = false; } (builtins.readFile file);
in
assert lib.assertMsg (lib.hasInfix ".${lib.substring 0 12 nixpkgsRev}" release)
  "nix/host.nix: the package allowlist does not match the locked nixpkgs revision";
rec {
  cache-proxy = script "ace-cache-proxy" ../host/cache_proxy.py;

  local-vms = lib.mapAttrs (system: image: pkgs.writeShellApplication {
    name = "ace-local-vm";
    runtimeInputs = [ cache-proxy pkgs.qemu_kvm pkgs.openssh pkgs.util-linux ];
    runtimeEnv = {
      ACE_IMAGE = "${image}/${image.passthru.filePath or image.filePath}";
      ACE_OVMF_CODE = "${pkgs.OVMF.fd}/FV/OVMF_CODE.fd";
      ACE_OVMF_VARS = "${pkgs.OVMF.fd}/FV/OVMF_VARS.fd";
      ACE_SOCAT = lib.getExe pkgs.socat;
      ACE_STORE_PATHS = storePaths;
    };
    text = ''exec ${lib.getExe (script "ace-local-vm-main" ../host/local_vm.py)} "$@"'';
  }) images;

  # The official grader: runs `solve` in a VM and confirms solves in BizHawk.
  grader = pkgs.writeShellApplication {
    name = "acekit";
    runtimeEnv = {
      # Each system's launcher, found by the task's `system`.
      ACE_LOCAL_VMS = "${pkgs.linkFarm "ace-local-vms" (lib.mapAttrs (_: lib.getExe) local-vms)}";
      ACE_BIZHAWK = lib.getExe ace.bizhawk.check;
    };
    text = ''exec ${ace.renderer}/bin/acekit "$@"'';
  };
}
