# Adding a console

Each console has one page here, which is also installed in its agent image at
`/etc/ace/docs/`. Write it for the agent: exact machine definition, submission
details, payload rules and tools.

| Part | Game Boy example |
|---|---|
| Reference emulator wrapper | `native/gbshim.c`, `src/acekit/sameboy.py` |
| Second emulator | Options for `src/acekit/libretro.py`, which works with any libretro core |
| Movie format and machine settings | `src/acekit/bk2.py` |
| Payload generator | `sm83` in `src/acekit/payloads.py` |
| Image module | `nix/systems/gameboy.nix` |
| Pilot task with a known solution | `tasks/gameboy/overrun` |

The grader currently assumes Game Boy in `grade.py`: button layout, address
range and emulator setup. Split those out when adding the second console.

| Console | Status | Notes |
|---|---|---|
| [Game Boy](gameboy.md) | Pilot working | BizHawk's SameBoy core, checked in BizHawk and Gambatte |
| SNES | Not started | Pick a BizHawk core. nixpkgs marks libretro's snes9x non-free, so use bsnes to cross-check |
| NES, Game Boy Advance | Not started | BizHawk has cores for both |
