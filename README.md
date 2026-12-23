# ACE benchmark (working title)

Measures whether AI models can achieve arbitrary code execution (ACE) in retro
games using only controller input. Everything runs offline in emulators.

The final name is undecided: "ACEBench" is already a tool-use benchmark.

## Outputs

| Flake output | What it is |
|---|---|
| `packages.x86_64-linux.grader` | `acekit`: grades submissions in a VM, and renders videos |
| `packages.x86_64-linux.acekit` | The same tool without the VM, as installed in agent images |
| `packages.x86_64-linux.bizhawk-check` | Plays a movie in headless BizHawk and dumps memory |
| `packages.x86_64-linux.task-gameboy-overrun` | Pilot task: homebrew ROM with a planted bug |
| `packages.x86_64-linux.agent-image-gameboy` | Bootable disk image for the agent VM |
| `packages.x86_64-linux.local-vm-gameboy` | Launches an isolated agent VM on this machine |
| `packages.x86_64-linux.cache-proxy` | The VM's only network route: an allowlisted package proxy |
| `packages.x86_64-linux.isolation-test` | Attacks a real VM's isolation from inside |
| `nixosModules.agent` | Base system shared by every console's image |
| `checks.x86_64-linux.*` | Task self-tests, answer-leak check and VM boot test |

```sh
nix flake check -L
nix run .#grader -- grade <task directory> <submission>
```

## Documentation

- [Architecture](docs/architecture.md): trust boundaries, tracks and open decisions
- [Running locally](docs/local-runs.md)
- [Agent environment](docs/environment.md): what the agent is told about its VM
- [Grading](docs/grading.md): what counts as ACE, and known gaps
- [Rendering videos](docs/rendering.md)
- Consoles: [Game Boy](docs/systems/gameboy.md), [adding a console](docs/systems/README.md)
