# BaseOfACEBench

Measures whether AI models can achieve arbitrary code execution (ACE) in retro
games using only controller input. Everything runs offline in emulators.

> [!NOTE]
> **This is a work in progress, not a finished benchmark.** Tasks, rules, scoring and file formats
> can still change, so don't compare results from different versions.

You need [Nix](https://nixos.org/download/) with flakes, on x86-64 Linux. The VMs also need KVM. No commercial games or
Nintendo BIOS files are included: [you supply your own](docs/runs.md). The pilot tasks are homebrew and work
without any. Finished solves are in [their own repo](https://github.com/BaseOfACEBench/solves).

## Outputs

| Flake output | What it is |
|---|---|
| `packages.x86_64-linux.grader` | `acekit`: grades submissions in a VM, and renders videos |
| `packages.x86_64-linux.acekit` | The same tool without the VM, as installed in agent images |
| `packages.x86_64-linux.emulators` | What `acekit` runs games on. GitHub's checks keep a copy |
| `packages.x86_64-linux.bizhawk-check` | Developer test: plays a short movie in the BizHawk application |
| `packages.x86_64-linux.task-<console>-overrun` | Pilot tasks: homebrew ROMs with a planted bug |
| `packages.x86_64-linux.agent-image-<console>` | Bootable disk image for the agent VM |
| `packages.x86_64-linux.local-vm-<console>` | Launches an isolated agent VM on this machine |
| `packages.x86_64-linux.cache-proxy` | The VM's only network route: an allowlisted package proxy |
| `packages.x86_64-linux.harness` | Our agent loop, for any model on OpenRouter or Amazon Bedrock |
| `packages.x86_64-linux.isolation-test` | Attacks a real VM's isolation from inside |
| `nixosModules.agent` | Base system shared by every console's image |
| `checks.x86_64-linux.*` | Task self-tests, answer-leak check and VM boot test |

`<console>` is `gameboy` (also for Game Boy Color), `gba`, `genesis` (also for Sega CD), `n64`, `nds`, `nes`, `ngpc` (Neo Geo
Pocket Color), `pce` (PC Engine, and also for TurboGrafx-16, SuperGrafx and their CD drive), `psx`,
`saturn`, `sms` (Master System, and also
for Game Gear), `snes` or `wonderswan` (also for WonderSwan Color).

```sh
nix flake check -L
nix run .#grader -- grade <task directory> <submission>
```

GitHub [runs the checks](.github/workflows/checks.yml) too: all of them for `main`, and for pull requests only those that need no
emulator. To run all of them for another branch, start the workflow by hand.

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
- Consoles: [Game Boy and Game Boy Color](docs/systems/gameboy.md), [Game Boy Advance](docs/systems/gba.md),
  [Genesis and Sega CD](docs/systems/genesis.md), [Master System and Game Gear](docs/systems/sms.md),
  [Nintendo 64](docs/systems/n64.md),
  [Nintendo DS](docs/systems/nds.md), [NES](docs/systems/nes.md), [Neo Geo Pocket Color](docs/systems/ngpc.md),
  [PC Engine, TurboGrafx-16 and SuperGrafx, also with CDs](docs/systems/pce.md), [PlayStation](docs/systems/psx.md),
  [Saturn](docs/systems/saturn.md), [SNES](docs/systems/snes.md),
  [WonderSwan and WonderSwan Color](docs/systems/wonderswan.md),
  [adding a console](docs/systems/README.md)

## License

[MIT](LICENSE), except for these parts, which build on other projects and are under the
[GNU GPL, version 3](LICENSES/GPL-3.0.txt):

- `nix/bsnes-sa1.patch`, a change to bsnes
- `nix/melonds-caches.patch`, a change to melonDS
- `nix/nymashock-hooks.patch`, `nix/turbonyma-hooks.patch`, `nix/ngp-hooks.patch` and `nix/saturnus-hooks.patch`, changes to Mednafen
- `host/ds_caches`, a program built on melonDS

`nix/gpgx-hooks.patch` changes Genesis Plus GX, so it is under
[that project's license](LICENSES/Genesis-Plus-GX.txt), which doesn't allow commercial use.

`nix/ares64-hooks.patch` changes ares, so it is under [that project's license](LICENSES/ares.txt).

The emulators and other tools that Nix downloads have their own licenses.

## Disclaimer

This project is not affiliated with, endorsed by or sponsored by Bandai, Hudson, NEC, Nintendo, Sega, SNK or Sony. Their
names and trademarks belong to them, and are only used here to say which consoles and games this is about.
