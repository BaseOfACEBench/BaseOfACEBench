# ACE benchmark (working title)

Measures whether AI models can achieve arbitrary code execution (ACE) in retro
games using only controller input. Everything runs offline in emulators.

The final name is undecided: "ACEBench" is already a tool-use benchmark.

## Outputs

| Flake output | What it is |
|---|---|
| `packages.x86_64-linux.grader` | `acekit`: emulator API, submission format and grader |
| `packages.x86_64-linux.task-gameboy-overrun` | Pilot task: homebrew ROM with a planted bug |
| `packages.x86_64-linux.agent-image-gameboy` | Bootable disk image for the agent VM |
| `nixosModules.agent` | Base system shared by every console's image |
| `checks.x86_64-linux.*` | Task self-tests, answer-leak check and VM boot test |

```sh
nix flake check -L
nix run .#grader -- grade <task directory> <submission.json>
```

## Documentation

- [Architecture](docs/architecture.md): trust boundaries, tracks and open decisions
- [Grading](docs/grading.md): what counts as ACE, and known gaps
- Consoles: [Game Boy](docs/systems/gameboy.md), [adding a console](docs/systems/README.md)
