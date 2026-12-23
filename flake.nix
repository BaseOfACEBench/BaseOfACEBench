{
  description = "Benchmark for arbitrary code execution in retro games";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs =
    { self, nixpkgs }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      ace = import ./nix/packages.nix { inherit pkgs; };
    in
    {
      packages.${system} = {
        inherit (ace) gbshim acekit;
        grader = ace.acekit;
        task-gameboy-overrun = ace.overrun;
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
