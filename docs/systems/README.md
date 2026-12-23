# Adding a console

Each console has one page here, which is also installed in its agent image at
`/etc/ace/docs/`. Write it for the agent: exact machine definition, submission
details, payload rules and tools.

| Part | Game Boy example |
|---|---|
| Reference emulator wrapper | `native/gbshim.c`, `src/acekit/sameboy.py` |
| Second emulator | Options for `src/acekit/libretro.py`, which works with any libretro core |
| Payload generator | `sm83` in `src/acekit/payloads.py` |
| Image module | `nix/systems/gameboy.nix` |
| Pilot task with a known solution | `tasks/gameboy/overrun` |

The grader currently assumes Game Boy in `grade.py`: button layout, address
range and emulator setup. Split those out when adding the second console.

| Console | Status | Notes |
|---|---|---|
| [Game Boy](gameboy.md) | Pilot working | SameBoy, checked against Gambatte |
| SNES | Not started | nixpkgs marks the snes9x core non-free, so consider bsnes |
| NES, Game Boy Advance | Not started | Cores are available in nixpkgs |
