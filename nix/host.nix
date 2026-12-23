# Host-side tooling: the package proxy and the local VM launcher.
{ pkgs, ace, nixpkgsRev, image }:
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

  local-vm = pkgs.writeShellApplication {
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
  };

  # The official grader: runs `solve` in a VM and confirms solves in BizHawk.
  grader = pkgs.writeShellApplication {
    name = "acekit";
    runtimeEnv = {
      ACE_LOCAL_VM = lib.getExe local-vm;
      ACE_BIZHAWK = lib.getExe ace.bizhawk.check;
    };
    text = ''exec ${ace.renderer}/bin/acekit "$@"'';
  };
}
