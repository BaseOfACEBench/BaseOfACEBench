# SNES

## Reference machine

| Setting | Value |
|---|---|
| Emulator | BizHawk 2.11.1, bsnes core (`BSNESv115+` in its menus) |
| Console | The one that `task.json` names: `SNES_US` (North American, NTSC, 60 Hz), or `SNES_EU` (European, PAL, 50 Hz) |
| Changed settings | `FastDSP`, `FastCoprocessors` and `UseRealTime` off, `Entropy` none, unlike BizHawk's defaults |
| Power-on RAM | Work RAM and the SA-1's internal RAM are all `$00` |
| Save data | None at the start: cartridge RAM is all `$FF` |
| Controllers | **Two** standard pads, one in each port. Opposite directions together are allowed |
| Input rate | One set of buttons per frame for each pad, so up to 24 bits |

Reset and Power are allowed as input. RAM survives Reset, but not Power.

A frame is 357366 master clocks at 21.477272 MHz on `SNES_US` (60.10 fps), and 425568 at 21.28137 MHz on `SNES_EU`
(50.01 fps). Many games check the region, and stop with a message on the wrong console.
Pass the console to the library and to `write_movie`: `Snes(rom, "SNES_EU")`. Both take `SNES_US` in the
examples below. The picture is always the middle 224 lines, so a European game with 239 loses a few at the top and bottom.

Mesen-S, a separate emulator, plays the first movie too, and the report has the outcome as
`second_emulator_agrees`. It doesn't change the verdict. It is `null` for movies that use
Reset or Power, and if `result_addr` is in the SA-1's internal RAM, which Mesen-S doesn't show.
The two can differ in small amounts of time and in what cartridge RAM holds at first, which matters for
games that depend on it.

## Games with an SA-1

Some cartridges, such as Super Mario RPG, have an SA-1: a second 65816 processor, three to
four times as fast as the console's own. Both run at once, with different views of memory:

| Memory | Name here | Console's processor | SA-1 |
|---|---|---|---|
| Work RAM, 128 KiB | `$7E0000`-`$7FFFFF` | Also `$0000`-`$1FFF` in banks `$00`-`$3F` and `$80`-`$BF` | Can't reach it |
| Internal RAM, 2 KiB | `$003000`-`$0037FF` | The same | Also `$0000`-`$07FF` |
| Cartridge RAM | `$400000` up | Also a window at `$6000`-`$7FFF`, chosen by `$2224` | Also a window at `$6000`-`$7FFF`, chosen by `$2225` |

The library always uses the names in the second column, for either processor.

- **Emulation:** every instruction of both processors runs in step with the other. When both want the
  same memory, the SA-1 waits, as on the real cartridge.
- **Taking over the SA-1 is enough.** The payload may run on either processor.
- From there you can also reach the other one. For example, the SA-1 can give the console's
  processor new interrupt addresses (`$2209`, `$220C`-`$220F`).
- RAM can be write-protected for each processor (`$2226`-`$222A`).

## Submission

Put a directory at `~/submission` with two files:

- **`solve`**, an executable run as `./solve <payload file> <output .bk2>`. It
  must write a BizHawk movie that makes the game run the payload.
- **`manifest.json`**, such as `{"payload_addr": "0x7F0000"}`: the address where
  your exploit puts the payload and then jumps.

You may add other files. `solve` runs once per payload, each time from a fresh
copy of the directory, with that directory as the working directory. It runs in a
new VM with the same preinstalled tools and `/task`, but **no network and nothing
from your home directory**, so anything added with `nix shell` is missing. It has
10 minutes per payload.

In games without an SA-1, cartridge RAM keeps the address that the game uses, such as `$700000`, and
payloads can't go there.

## Payload

The payload is 64 bytes of 65816 machine code that you will not have seen, or fewer
if `task.json` has a `payload_size`. It disables interrupts, sets the processor modes it
needs, writes 16 bytes at `result_addr`, then loops forever. It only works at
`payload_addr`. It has to:

1. be in memory, complete and unmodified, when either processor first executes
   `payload_addr`;
2. be entirely in work RAM, the SA-1's internal RAM, or cartridge RAM, without
   overlapping the result area.

Write `payload_addr` in the manifest as in the table above, but jumping to it through another
address of the same byte also counts. **The processor that runs the payload must be able to write to
`result_addr`,** so cartridge RAM is a good place for it in a game with an SA-1.

The grader uses several payloads, and all of them must work. Together they use
every byte value, and each has the same byte twice in a row somewhere.

If your `solve` can also take a bigger payload, add its size to the manifest, such as
`"max_payload_size": 1024`, up to 4096. `solve` then gets files of either size,
never one in between. The grader tests the bigger size once and reports the result. It
doesn't affect the verdict.

## Movies

`acekit.bk2.write_movie` writes a valid movie from one button mask per frame:

```python
import sys
from acekit.bk2 import write_movie

rom = open("/task/game.sfc", "rb").read()
write_movie(sys.argv[2], [0] * 400 + [0x08] * 2 + [0], rom, "SNES_US")  # Press Start.
```

| Bit | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Player 1 | B | Y | Select | Start | Up | Down | Left | Right | A | X | L | R |

This is the order in which a pad sends its buttons. The console reads the first one into the
*highest* bit: `$4219` has B in bit 7 and Right in bit 0, and `$4218` has A in bit 7 and R in bit 4.
Player 2 has the same buttons in bits 12 to 23. Bit 24 is Reset, and bit 25 is Power.

Say what is happening with subtitles, which BizHawk also shows. They don't affect
grading. The [video](../rendering.md) shows any message, and gives these two a
special meaning:

```python
from acekit.bk2 import ACE_START, PAYLOAD_ENTRY
write_movie(..., subtitles=[(first_frame, frames, ACE_START), (first_frame, frames, PAYLOAD_ENTRY)])
```

`ACE_START` is where a viewer first sees the game do something weird, not where the setup
begins. `PAYLOAD_ENTRY` is where the payload itself goes in.

Movies made another way must use the `BSNESv115+` core with the settings above, start from
power-on, and have the SHA-1 of the whole ROM file in the header. The ROM must not have a 512-byte
copier header. Published movies usually use another core or emulator, and lose sync here
sooner or later.

## Tools

```sh
acekit grade /task ~/submission                        # same tests as the real grader
acekit make-movie /task ~/submission my.bin out.bk2    # use your own payload
```

The real grader uses the same emulator library.

```python
from acekit.snes import SA1, Snes

with Snes(open("/task/game.sfc", "rb").read()) as snes:
    snes.watch_exec(0x7E2000)      # record when either processor executes this address
    snes.watch_write(0x400100)     # record what writes to this address
    snes.frame(0, 400)             # run 400 frames with nothing held
    state = snes.save_state()
    snes.frame(0x08)               # hold Start for one frame
    for hit in snes.hits():        # frame, address, and the registers of both processors
        print(hit.frame, hex(hit.addr), "SA-1" if hit.on_sa1 else "main", hex(hit.pc), hex(hit.sa1_pc))
    print(snes.registers(), snes.read(0x7E0000, 16).hex())
    open("screen.png", "wb").write(snes.screenshot())
    snes.load_state(state)

with Snes(open("/task/game.sfc", "rb").read(), trace=True) as snes:
    snes.frame(0, 60)
    print([(hex(a & 0xFFFFFF), "SA-1" if a & SA1 else "main") for a in snes.trace(200)])
```

`trace` can go back 65536 instructions of both processors together. One that waits in a loop fills that
quickly. Watches and tracing slow emulation. In write hits, `pc` can already be past the instruction. Writes by
the SA-1's DMA are reported. Its writes through the bitmap view of cartridge RAM (banks `$60`-`$6F`) show that
address, not the byte behind it. Writes by the console's own DMA are not. `read` returns no hardware
registers.

`ca65 --cpu 65816` and `ld65` assemble code. `r2 -a snes` disassembles it. Ghidra doesn't know this processor. The disassembly depends on
whether registers are 8 or 16 bits wide at that point, which `p` in the hits tells you.
