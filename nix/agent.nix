# Base system for every agent VM. Console-specific tools live in ./systems.
#
# Network policy is NOT set here: an agent may find a way to become root, so
# isolation has to be enforced by whatever launches the VM.
{ ace }:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  pythonEnv = ace.python.withPackages (p: [
    ace.acekit-lib
    p.unicorn
    p.capstone
    p.keystone-engine
    p.numpy
    p.pillow
  ]);
in
{
  options.ace.packageCache = {
    address = lib.mkOption {
      type = lib.types.str;
      default = "10.0.2.100";
      description = "Address of the package proxy, as seen from the VM.";
    };
    port = lib.mkOption {
      type = lib.types.port;
      default = 8080;
    };
  };

  config = {
    system.stateVersion = "26.11";
    networking.hostName = lib.mkDefault "agent";
    documentation.nixos.enable = false;

    # Placeholders so the bare configuration evaluates; image variants override them.
    fileSystems."/" = lib.mkDefault {
      device = "/dev/disk/by-label/nixos";
      fsType = "ext4";
    };
    boot.loader.grub.device = lib.mkDefault "nodev";

    users.users.agent = {
      isNormalUser = true;
      uid = 1000;
    };
    security.sudo.enable = false;

    environment.etc."ace/docs/environment.md".source = ../docs/environment.md;
    # The VM is disposable, so acekit may run `solve` directly.
    environment.variables = ace.env // { ACEKIT_DISPOSABLE = "1"; };
    environment.systemPackages = [
      pythonEnv
      (ace.acekitCommand pythonEnv)
      pkgs.radare2
      pkgs.gcc
      pkgs.gdb
      pkgs.gnumake
      pkgs.git
      pkgs.curl
      pkgs.jq
      pkgs.ripgrep
      pkgs.file
      pkgs.xxd
      pkgs.tmux
    ];

    # Packages come only from the proxy. Nix still verifies cache.nixos.org's
    # signatures, so the proxy cannot substitute its own content.
    networking.hosts.${config.ace.packageCache.address} = [ "ace-cache" ];
    nix.settings = {
      substituters = lib.mkForce [ "http://ace-cache:${toString config.ace.packageCache.port}" ];
      experimental-features = [
        "nix-command"
        "flakes"
      ];
      flake-registry = "";
    };

    # The launcher passes a per-run SSH key as a systemd credential.
    services.openssh = {
      enable = true;
      settings.PasswordAuthentication = false;
      settings.PermitRootLogin = "no";
    };
    systemd.services.ace-ssh-key = {
      wantedBy = [ "multi-user.target" ];
      before = [ "sshd.service" ];
      unitConfig.ConditionCredential = "ace.ssh-key";
      serviceConfig = {
        Type = "oneshot";
        ImportCredential = "ace.ssh-key";
      };
      script = ''
        mkdir -p /etc/ssh/authorized_keys.d
        install -m 0444 "$CREDENTIALS_DIRECTORY/ace.ssh-key" /etc/ssh/authorized_keys.d/agent
      '';
    };

    fileSystems."/task" = {
      device = "task";
      fsType = "9p";
      options = [
        "trans=virtio"
        "version=9p2000.L"
        "ro"
        "nofail"
        "x-systemd.device-timeout=5s"
      ];
    };
    boot.initrd.availableKernelModules = [
      "virtio_pci"
      "virtio_blk"
      "virtio_net"
      "9p"
      "9pnet_virtio"
    ];
    boot.kernelParams = [ "console=ttyS0" ];
    boot.growPartition = true;
  };
}
