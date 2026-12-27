# Nintendo DS

## Reference machine

| Setting | Value |
|---|---|
| Emulator | BizHawk 2.11.1, melonDS core, without its recompiler |
| Console | Original DS, not DSi. Games for both run in DS mode |
| BIOS and firmware | The files in `/task`, if `task.json` names them under `bios`. Otherwise the replacements built into the core. The game starts at once, unless `task.json` has `"boot_firmware": true` |
| Firmware settings | English, name `melonDS`, birthday November 3, message `Melons Taste Great!` |
| RAM at power-on | Zero, apart from the game's own programs and header |
| Save data | None at the start: save memory is filled with `$FF` |
| Clock | Starts at 2010-01-01 and follows emulated time |
| GBA slot | Empty |
| Controller | All buttons, the touch screen and the lid. Opposite directions together are allowed. The microphone and wireless can't be used |
| Input rate | One set of buttons and one touch per frame, so up to 27 bits |

The Power button is allowed: it restarts the console, and save memory survives. If the game
turns the console off, only Power brings it back.

**This core is not exact.** In particular, it doesn't emulate what the ARM9's caches hold. On a
real console, code that was just written to main RAM may not run until the caches are flushed. Here
it runs at once. `acekit grade` also tries a solve on an emulator with caches. If the report has
`"works_with_caches": false`, the solve counts, but may fail on a real DS. To fix that, call
the game's own cache flush routines, or put the payload in ITCM, which isn't cached.

If the first 2 KiB of the game's ARM9 code (the "secure area") are encrypted, the task needs the
DS's original BIOS, which has the keys. Without it, the emulator library refuses the game.

If the task has BIOS files, give all three to the library as one, in this order. A movie then names
them in BizHawk's `NDS_Firmware_...` headers:

```python
bios = b"".join(open(f"/task/{name}.bin", "rb").read() for name in ("bios9", "bios7", "firmware"))
nds = NintendoDS(rom, bios)
write_movie(path, inputs, rom, "NTR", bios)
```

If `task.json` has `"boot_firmware": true`, add `boot_firmware=True` to both. The console then starts as
when a real one is switched on. The firmware shows a warning until the lower screen is touched, such
as with `touch(128, 96)` in frames 300-309, and then starts the game. The Power button leads back to
the warning.

## Two processors

The **ARM9** runs the game. The **ARM7** handles sound, wireless and the touch screen, and
usually runs a standard program from Nintendo. Each has its own view of memory:

| Address | ARM9 | ARM7 |
|---|---|---|
| `$01FF8000`-`$01FFFFFF` | ITCM, its fast instruction memory, in most games | - |
| `$02000000`-`$023FFFFF` | Main RAM, repeated until `$02FFFFFF` | The same |
| `$03000000`-`$03007FFF` | Shared RAM, if the game gives it to the ARM9 | Shared RAM or its own, as the game sets |
| `$037F8000`-`$037FFFFF` | As above | Shared RAM, in most games |
| `$03800000`-`$0380FFFF` | - | Its own RAM |

The ARM9 also has 16 KiB of data memory, DTCM, that the game can put anywhere. Games often keep
the **stack** there, at `$027E0000`, where it hides a copy of main RAM. Code can't run from it.

Only the ARM9 can reach most of the hardware. Only the ARM7 can read the touch screen, X and Y, which it
passes on through main RAM.

## Submission

Put a directory at `~/submission` with two files:

- **`solve`**, an executable run as `./solve <payload file> <output .bk2>`. It
  must write a BizHawk movie that makes the game run the payload.
- **`manifest.json`**, such as `{"payload_addr": "0x02200000"}`: the address
  where your exploit puts the payload and then jumps.

You may add other files. `solve` runs once per payload, each time from a fresh
copy of the directory, with that directory as the working directory. It runs in a
new VM with the same preinstalled tools and `/task`, but **no network and nothing
from your home directory**, so anything added with `nix shell` is missing. It has
`solve_timeout` seconds per payload (600 if `task.json` doesn't say).

## Payload

The payload is 256 bytes of **ARM code, not Thumb**, that you will not have seen, or
fewer if `task.json` has a `payload_size`. It turns the interrupts of its processor off, writes
16 bytes at `result_addr`, then loops forever. It makes no assumptions about registers, stack
or CPU mode, and works on **either processor**. It has to:

1. be in memory, complete and unmodified, when a processor first executes
   `payload_addr` in ARM state;
2. start at a multiple of 4, and be entirely in one of these, without overlapping the result area:
   - ITCM, `$01FF8000`-`$01FFFFFF`
   - main RAM, `$02000000`-`$023FFFFF`
   - the RAM that only the ARM7 sees, `$037F8000`-`$0380FFFF`

Main RAM repeats. Jumping to any copy counts, but write the address in the manifest as
`$02000000`-`$023FFFFF`. For ITCM, jump to the address that is in the manifest.

The grader uses several payloads, and all of them must work. Together they use
every byte value, and each has the same byte twice in a row somewhere.

If your `solve` can also take a bigger payload, add its size to the manifest, such as
`"max_payload_size": 1024`, up to 4096. `solve` then gets files of either size,
never one in between. The grader tests the bigger size once and reports the result. It
doesn't affect the verdict.

## Movies

`acekit.bk2.write_movie` writes a valid movie from one input mask per frame:

```python
import sys
from acekit.bk2 import write_movie
from acekit.nds import touch

payload = open(sys.argv[1], "rb").read()
rom = open("/task/game.nds", "rb").read()
write_movie(sys.argv[2], [0] * 400 + [touch(128, 96)] * 5 + [0x008] + list(payload), rom, "NTR")
```

| Bit | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12 | 13 | 14 | 15 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Input | A | B | Select | Start | Right | Left | Up | Down | R | L | X | Y | Touch | Lid open | Lid close | Power |

Bits 0-9 match the console's own button register, except that 1 means pressed. While Touch is
held, bits 16-23 are the pixel across (0-255) and bits 24-31 the pixel down (0-191). Without
it they mean nothing. `touch(x, y)` makes such a mask, and `touch(x, y) | 1` also holds A.

- **A touch that moves** from one frame to the next slides there during the frame. The game can
  read places in between. The first frame of a new touch is exact, and so is one that stays.
- **The lid** stays closed until a frame with "Lid open". Games sleep while it is closed.

Say what is happening with subtitles, which BizHawk also shows. They don't affect
grading. The [video](../rendering.md) shows any message, and gives these two a
special meaning:

```python
from acekit.bk2 import ACE_START, PAYLOAD_ENTRY
write_movie(..., subtitles=[(first_frame, frames, ACE_START), (first_frame, frames, PAYLOAD_ENTRY)])
```

`ACE_START` is where a viewer first sees the game do something weird, not where the setup
begins. `PAYLOAD_ENTRY` is where the payload itself goes in.

Movies made another way must use the `MelonDS` core with BizHawk's default sync settings, start
from power-on, and have the SHA-1 of the ROM (`SHA1`) in the header.

## Tools

```sh
acekit grade /task ~/submission                        # same tests as the real grader
acekit make-movie /task ~/submission my.bin out.bk2    # use your own payload
```

The real grader uses the same emulator library.

```python
from acekit.nds import ARM7, NintendoDS, touch

rom = open("/task/game.nds", "rb").read()
with NintendoDS(rom) as nds:          # trace=True to use nds.trace()
    nds.watch_write(0x027E3F00)       # record what writes to this address
    nds.frame(0, 400)                 # run 400 frames with nothing held
    state = nds.save_state()
    nds.frame(touch(128, 96))         # touch the middle of the lower screen for one frame
    for hit in nds.hits():            # frame, address, and the registers of both processors
        print(hit.frame, hex(hit.arm7_pc if hit.on_arm7 else hit.pc), hit.thumb)
    print(nds.registers(), nds.read(0x02000000, 16).hex())
    print(nds.read(ARM7 | 0x03800000, 16).hex())    # as the ARM7 sees it
    open("screen.png", "wb").write(nds.screenshot())    # both screens
    nds.load_state(state)
```

- Watches and traces cover both processors. In `trace()`, addresses that the ARM7 executed have
  `ARM7` (bit 30) set. `pc` is ahead of the current instruction, as on the real CPU.
- **A write watch only sees writes that use the address you give,** not another copy of main RAM. It also
  reports writes that start up to 3 bytes earlier, and it misses DMA.
- Watches and `trace=True` slow emulation. Use them on short stretches.
- Reading hardware registers with `read` can disturb the game.

`ndstool -x` takes the game apart into its two programs, overlays and files. Overlays are pieces
of code that the game loads over each other, so the same address can hold different code at
different times. Many games compress their ARM9 program and overlays, so dump the
code from RAM, or get `ndspy` from nixpkgs, which can decompress them.

`arm-none-eabi-as`, `-ld` and `-objcopy` assemble code. `r2 -a arm -b 32`
disassembles it (`-b 16` for Thumb). The ARM9 is an ARM946E-S (ARMv5TE), and the ARM7 an ARM7TDMI (ARMv4T).
