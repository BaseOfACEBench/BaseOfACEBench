# BaseOfACEBench

Measures whether AI models can achieve arbitrary code execution (ACE) in retro
games using only controller input. Everything runs offline in emulators.

## Outputs

| Flake output | What it is |
|---|---|
| `packages.x86_64-linux.grader` | `acekit`: grades submissions in a VM, and renders videos |
| `packages.x86_64-linux.acekit` | The same tool without the VM, as installed in agent images |
| `packages.x86_64-linux.bizhawk-check` | Developer test: plays a short movie in the BizHawk application |
| `packages.x86_64-linux.task-<console>-overrun` | Pilot tasks: homebrew ROMs with a planted bug |
| `packages.x86_64-linux.agent-image-<console>` | Bootable disk image for the agent VM |
| `packages.x86_64-linux.local-vm-<console>` | Launches an isolated agent VM on this machine |
| `packages.x86_64-linux.cache-proxy` | The VM's only network route: an allowlisted package proxy |
| `packages.x86_64-linux.harness` | Our agent loop, for any model on OpenRouter or Amazon Bedrock |
| `packages.x86_64-linux.isolation-test` | Attacks a real VM's isolation from inside |
| `nixosModules.agent` | Base system shared by every console's image |
| `checks.x86_64-linux.*` | Task self-tests, answer-leak check and VM boot test |

`<console>` is `gameboy`, `gba`, `genesis`, `nds`, `nes` or `snes`.

```sh
nix flake check -L
nix run .#grader -- grade <task directory> <submission>
```

## Documentation

- [Architecture](docs/architecture.md): trust boundaries, tracks and open decisions
- [What defines a run](docs/runs.md), including the ROM and BIOS you supply
- [Running locally](docs/local-runs.md)
- [Running in Harbor](docs/harbor.md), with any agent it supports
- [Trying a game in Claude Code](docs/claude-code-prompt.md)
- [Agent environment](docs/environment.md): what the agent is told about its VM
- [Grading](docs/grading.md): what counts as ACE, and known gaps
- [Rendering videos](docs/rendering.md)
- [Publishing to YouTube](docs/publishing.md)
- Consoles: [Game Boy](docs/systems/gameboy.md), [Game Boy Advance](docs/systems/gba.md),
  [Genesis](docs/systems/genesis.md), [Nintendo DS](docs/systems/nds.md), [NES](docs/systems/nes.md), [SNES](docs/systems/snes.md),
  [adding a console](docs/systems/README.md)
