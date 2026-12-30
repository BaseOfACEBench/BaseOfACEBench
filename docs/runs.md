# What defines a run

Two runs with the same definition play out identically, frame by frame.

| Part | Recorded as |
|---|---|
| Emulator | BizHawk version and core, such as `BizHawk 2.11.1`, `mGBA` |
| Console model | Such as `DMG_B` or `AGB` |
| Emulator settings | BizHawk's sync settings |
| Game | SHA-1 of the ROM, or of each file of a game with discs |
| BIOS | SHA-1 of each file, or null when BizHawk's built-in replacement is used |
| Starting state | Always power-on with blank save data |
| Input | SHA-1 of the movie |

The grader writes this to `report.json`, along with each payload's SHA-1. The
movie also names its ROM and BIOS, using BizHawk's own headers: `SHA1`, and `FirmwareSHA1` or
a name with `_Firmware_`. The grader rejects a movie that names a different one.

For an agent's run, `run.json` in the run directory also records the VM image,
its resources, whether it had the package proxy, and the command.

## Supplying a ROM and BIOS

`task.json` names the files and their hashes. The files are never in this repo:

```json
"rom":  {"file": "game.gba", "sha1": "..."},
"bios": {"file": "bios.bin", "sha1": "..."}
```

A commercial game's task also describes the ROM, copied from the
[No-Intro](https://no-intro.org/) entry with the same SHA-1:

```json
"title": "Mega Man - Battle Network 2",
"rom": {"file": "game.gba", "sha1": "601b...",
        "name": "Mega Man - Battle Network 2 (USA)", "region": "USA", "revision": null}
```

Use the No-Intro name exactly. `revision` is its tag, such as `Rev 1`, or null if it
has none. This is for people: only the SHA-1 decides which ROM is accepted. Nothing
here looks it up for you.

A game on CD is a .cue file, and the other files that belong to it go in `files`. It needs a BIOS: 512 KiB for the
[PlayStation](systems/psx.md#for-task-authors) and the [Saturn](systems/saturn.md#for-task-authors), 128 KiB for the
[Sega CD](systems/genesis.md#for-task-authors), and for the PC Engine a [System Card](systems/pce.md#for-task-authors) of 256 KiB.

To test your BIOS files for the Saturn and Sega CD, which can be of any region, in any order:

```sh
nix run .#test-original-cd-bios -- bios/saturn_jp.bin bios/segacd_us.bin
```

It starts a small game of ours with each, here and in BizHawk. To make a disc that the BIOS takes for genuine, it uses Sega's own code from
your file.

Use `null` for `bios` on the Game Gear, Genesis, Master System, Neo Geo Pocket Color, NES, Nintendo 64, PC Engine without a CD drive, SNES and WonderSwan, which start without one.

The Game Boy and Game Boy Color can use the replacement built into BizHawk (`null`) or your own boot
ROM: 256 bytes for `DMG_B`, 2304 for `CGB_E`. Prefer the original if you have it. It takes a different time to start
the game, so a movie made for one doesn't work with the other. BizHawk recommends these:

| Console | SHA-1 |
|---|---|
| `DMG_B` | `4ed31ec6b0b175bb109c0eb5fd3d193da823339f` |
| `CGB_E` | `1293d68bf9643bc4f36954c1e80e38f39864528d` |

The DS can use BizHawk's replacements (`null`) or your own files. It needs all three, in this order:

```json
"bios": [{"file": "bios9.bin", "sha1": "..."},
         {"file": "bios7.bin", "sha1": "..."},
         {"file": "firmware.bin", "sha1": "..."}]
```

They are the ARM9 BIOS (4 KiB), the ARM7 BIOS (16 KiB) and the firmware (128, 256 or 512 KiB) of a
DS or DS Lite. A game with an encrypted secure area only runs with the original BIOS. The firmware's
user settings are replaced with fixed ones.

Normally the DS skips its firmware and the game starts at once. With `"boot_firmware": true` in
`task.json`, the firmware starts first, as when a real DS is switched on. This needs the original BIOS
files, and the ROM needs its original header. `solve` must then touch the screen to pass the warning,
which takes about 5 seconds.

To test all this with your files, which need to be unmodified:

```sh
nix run .#test-original-ds-bios -- bios9.bin bios7.bin firmware.bin
```

BizHawk may warn "Hacked firmware detected!" when you play a movie with firmware from a modified DS.
Click OK: the movie still plays.

Combine a definition with your own files like this. For the DS, give `--bios` three times:

```sh
nix run .#grader -- prepare <definition directory> <new task directory> --rom game.gba --bios bios.bin
```

The result is a complete task directory. A wrong file is refused here, and again
before every run. The agent and `solve` can read both files in `/task`.

Keep these directories out of the repo. Git ignores `runs/`, and `bios/`, which is a good place for your BIOS files.
