{
  description = "Benchmark for arbitrary code execution in retro games";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs =
    { self, nixpkgs }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      ace = import ./nix/packages.nix { inherit pkgs; };
      host = import ./nix/host.nix {
        inherit pkgs;
        nixpkgsRev = nixpkgs.rev;
        image = self.packages.${system}.agent-image-gameboy;
      };
    in
    {
      packages.${system} = {
        inherit (ace) gbshim acekit renderer;
        grader = ace.acekit;
        task-gameboy-overrun = ace.overrun;
        inherit (host) cache-proxy;
        local-vm-gameboy = host.local-vm;
        isolation-test = pkgs.writeShellApplication {
          name = "ace-isolation-test";
          text = ''
            dir=$(mktemp -d)
            echo "logs: $dir/run"
            ${host.local-vm}/bin/ace-local-vm --task ${ace.overrun} --run-dir "$dir/run" \
              -- bash -s < ${./host/isolation_probe.sh}
          '';
        };
        agent-image-gameboy = self.nixosConfigurations.agent-gameboy.config.system.build.images.raw-efi;
      };

      nixosModules.agent = import ./nix/agent.nix { inherit ace; };

      # One configuration per console. The task is attached at launch, not baked in.
      nixosConfigurations.agent-gameboy = nixpkgs.lib.nixosSystem {
        inherit system;
        modules = [
          self.nixosModules.agent
          ./nix/systems/gameboy.nix
        ];
      };

      checks.${system} = import ./nix/checks.nix { inherit self pkgs ace; };
    };
}
