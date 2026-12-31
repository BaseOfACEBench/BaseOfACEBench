{
  description = "BaseOfACEBench: arbitrary code execution in retro games";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs =
    { self, nixpkgs }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      inherit (pkgs) lib;
      ace = import ./nix/packages.nix { inherit pkgs; };

      # Consoles. Each has a module in nix/systems, an agent image and a VM launcher.
      consoles = [ "gameboy" "gba" "genesis" "n64" "nds" "nes" "ngpc" "pce" "psx" "saturn" "sms" "snes" "wonderswan" ];
      perConsole = prefix: f: lib.listToAttrs (map (c: lib.nameValuePair "${prefix}${c}" (f c)) consoles);

      host = import ./nix/host.nix {
        inherit pkgs ace;
        nixpkgsRev = nixpkgs.rev;
        images = lib.genAttrs consoles (c: self.packages.${system}."agent-image-${c}");
      };

      harbor = import ./nix/harbor.nix {
        inherit pkgs ace consoles host;
        toolsFor = c: self.nixosConfigurations."agent-${c}".config.system.path;
        nixpkgsSource = nixpkgs.outPath;
      };
    in
    {
      packages.${system} = {
        inherit (ace) acekit test-original-ds-bios test-original-cd-bios;
        bizhawk-check = ace.bizhawk.check;
        # All that `acekit` needs to run games. It takes long to build and rarely changes, so CI keeps it.
        emulators = pkgs.writeText "emulators.json" (builtins.toJSON ace.env);
        upload = ace.uploader;
        inherit (host) cache-proxy grader;
        harbor-export = harbor.export;
        harness = import ./nix/harness.nix { inherit pkgs; };
        isolation-test = pkgs.writeShellApplication {
          name = "ace-isolation-test";
          text = ''
            dir=$(mktemp -d)
            echo "logs: $dir/run"
            ${lib.getExe host.local-vms.gameboy} --task ${ace.tasks.gameboy.task} --run-dir "$dir/run" \
              -- bash -s < ${./host/isolation_probe.sh}
          '';
        };
      }
      // perConsole "local-vm-" (c: host.local-vms.${c})
      // lib.mapAttrs' (c: t: lib.nameValuePair "task-${c}-overrun" t.task) ace.tasks
      // perConsole "agent-image-" (c:
        self.nixosConfigurations."agent-${c}".config.system.build.images.raw-efi);

      nixosModules.agent = import ./nix/agent.nix { inherit ace; };

      # One configuration per console. The task is attached at launch, not baked in.
      nixosConfigurations = perConsole "agent-" (c: nixpkgs.lib.nixosSystem {
        inherit system;
        modules = [ self.nixosModules.agent ./nix/systems/${c}.nix ];
      });

      # The agent VM's tools, for working on a game without the VM.
      devShells.${system} = lib.genAttrs consoles (c: pkgs.mkShellNoCC (ace.env // {
        packages = [ self.nixosConfigurations."agent-${c}".config.system.path ];
      })) // {
        harness = pkgs.mkShell {
          packages = [ pkgs.cargo pkgs.rustc pkgs.clippy pkgs.rust-analyzer pkgs.cmake ];
        };
      };

      checks.${system} = import ./nix/checks.nix { inherit self pkgs ace consoles; };
    };
}
