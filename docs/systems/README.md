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

| Console | Status | Notes |
|---|---|---|
| [Game Boy](gameboy.md) | Pilot working | BizHawk's SameBoy core, checked in BizHawk and Gambatte |
| [Game Boy Advance](gba.md) | Pilot working | BizHawk's mGBA core, checked in BizHawk. No second emulator yet |
| SNES | Not started | Pick a BizHawk core. nixpkgs marks libretro's snes9x non-free, so use bsnes to cross-check |
| NES | Not started | BizHawk has cores for it |
