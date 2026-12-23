# Adding a console

Each console has one page here, which is also installed in its agent image at
`/etc/ace/docs/`. Write it for the agent: exact machine definition, submission
details, payload rules and tools.

| Part | Game Boy Advance example |
|---|---|
| Reference emulator wrapper | `native/gbashim.c`, `src/acekit/mgba.py`. Shared parts are in `emulator.py` |
| Movie format, machine settings, whether it needs a BIOS | `CONSOLES` in `src/acekit/bk2.py` |
| Payload generator | `arm` in `src/acekit/payloads.py` |
| Everything above, tied together | `SYSTEMS` in `src/acekit/systems.py` |
| Image module, and the console's name in the flake | `nix/systems/gba.nix`, `consoles` in `flake.nix` |
| Pilot task with a known solution | `tasks/gba/overrun`, `tasks` in `nix/packages.nix`, `facts` in `nix/checks.nix` |
| Buttons in videos, and a branding strip | `src/acekit/render.py`, `assets/branding/` |
| Second emulator (optional) | `_second_emulator` in `src/acekit/grade.py` |

Some BizHawk cores, such as the Genesis one, run inside its Waterbox host. Three
things then differ, all handled in `genshim.c` and `genesis.py`:

- A forked process shares the console's memory with its parent instead of getting a
  copy, and both crash or corrupt each other. The console has to be saved before
  each fork and rebuilt in the child.
- The host prints messages to stdout, where the grader's report goes.
- Callbacks into our code have to be registered with the host.

| Console | Status | Notes |
|---|---|---|
| [Game Boy](gameboy.md) | Pilot working | BizHawk's SameBoy core, checked against Gambatte |
| [Game Boy Advance](gba.md) | Pilot working | BizHawk's mGBA core. No second emulator yet |
| [Genesis](genesis.md) | Pilot working | BizHawk's Genesis Plus GX core. PicoDrive, its other Genesis core, can't report what the CPU executes. No second emulator yet |
| SNES | Not started | Pick a BizHawk core. nixpkgs marks libretro's snes9x non-free, so use bsnes to cross-check |
| NES | Not started | BizHawk has cores for it |
