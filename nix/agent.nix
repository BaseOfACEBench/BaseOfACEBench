# Base system for every agent VM. Console-specific tools live in ./systems.
#
# Network policy is NOT set here: an agent may find a way to become root, so
# isolation has to be enforced by whatever launches the VM.
{ ace }:
{ lib, pkgs, ... }:
{
  system.stateVersion = "26.11";
  networking.hostName = lib.mkDefault "agent";
  documentation.nixos.enable = false;

  # Placeholders so the bare configuration evaluates; image variants override them.
  fileSystems."/" = lib.mkDefault { device = "/dev/disk/by-label/nixos"; fsType = "ext4"; };
  boot.loader.grub.device = lib.mkDefault "nodev";

  users.users.agent = {
    isNormalUser = true;
    uid = 1000;
  };
  security.sudo.enable = false;

  environment.variables = ace.env;
  environment.systemPackages = [
    ace.acekit
    (ace.python.withPackages (p: [ ace.acekit p.unicorn p.capstone p.keystone-engine p.numpy p.pillow ]))
    pkgs.radare2
    pkgs.gcc
    pkgs.gdb
    pkgs.gnumake
    pkgs.git
    pkgs.jq
    pkgs.ripgrep
    pkgs.file
    pkgs.xxd
    pkgs.tmux
  ];
}
