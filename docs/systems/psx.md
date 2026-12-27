# PlayStation

## Reference machine

| Setting | Value |
|---|---|
| Emulator | BizHawk 2.11.1, Nymashock core (Mednafen) |
| Console | North American, 60 Hz |
| BIOS | The file that `task.json` names, at `/task/bios.bin`. It starts first, and loads the game from the disc |
| Disc | `/task/game.bin`, one data track with 2352 bytes per sector. It can't be changed or taken out |
| Memory card | A blank one in slot 1. None in slot 2 |
| Controller | One DualShock in port 1. It starts in digital mode, where the game can't see the sticks. The Analog button changes the mode. Opposite directions together are allowed |
| Input rate | One set of buttons and one place per stick per frame, so up to 49 bits |

Reset and Power are allowed as input. Both clear all RAM.

## The instruction cache

The CPU has an instruction cache of 4 KiB, and the emulator does too. **It doesn't notice
when memory changes.** If you overwrite code that ran recently, the CPU can still run the
old code, or a mix of 16-byte pieces of both. Memory that never held code is safe. So is code
that was pushed out: each address shares its place in the cache with every other address
that has the same lowest 12 bits. The BIOS function `FlushCache` empties the cache: put `0x44`
in `t1`, and call `0xA0`. Code run through `0xA0000000`-`0xA01FFFFF` isn't cached.

An instruction in the delay slot after a jump or branch runs before the jump. The result
of a load isn't ready for the instruction right after it.

## Submission

Put a directory at `~/submission` with two files:

- **`solve`**, an executable run as `./solve <payload file> <output .bk2>`. It
  must write a BizHawk movie that makes the game run the payload.
- **`manifest.json`**, such as `{"payload_addr": "0x80030000"}`: the address
  where your exploit puts the payload and then jumps.

You may add other files. `solve` runs once per payload, each time from a fresh
copy of the directory, with that directory as the working directory. It runs in a
new VM with the same preinstalled tools and `/task`, but **no network and nothing
from your home directory**, so anything added with `nix shell` is missing. It has
`solve_timeout` seconds per payload (600 if `task.json` doesn't say).

## Payload

The payload is 256 bytes of **MIPS code** that you will not have seen, or fewer if
`task.json` has a `payload_size`. It turns interrupts off, writes 16 bytes at
`result_addr`, then loops forever. It makes no assumptions about registers or stack. It only
works at `payload_addr`. It has to:

1. be in memory, complete and unmodified, when the CPU first executes
   `payload_addr`, and that must be the new code, not old code from the cache;
2. start at a multiple of 4, and be entirely in main RAM (`0x80000000`-`0x801FFFFF`),
   without overlapping the result area.

Main RAM repeats in other places, such as `0x00000000` and `0xA0000000`. Jumping to any copy
counts, but write the address in the manifest as `0x80000000`-`0x801FFFFF`.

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

payload = open(sys.argv[1], "rb").read()
rom = open("/task/game.bin", "rb").read()
bios = open("/task/bios.bin", "rb").read()
write_movie(sys.argv[2], [0] * 500 + [0x0008] + [b << 8 for b in payload], rom, "PSX_US", bios)
```

| Bit | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 |
|---|---|---|---|---|---|---|---|---|
| Button | Select | L3 | R3 | Start | Up | Right | Down | Left |

| Bit | 8 | 9 | 10 | 11 | 12 | 13 | 14 | 15 |
|---|---|---|---|---|---|---|---|---|
| Button | L2 | R2 | L1 | R1 | Triangle | Circle | Cross | Square |

Bit 16 is Analog, bit 17 is Reset, and bit 18 is Power. Bits 0-15 are in the order in which the
pad sends them, where 0 means pressed. L3 and R3 do nothing in digital mode.

Bits 32-63 are the sticks, in the order in which the pad sends them: right stick across and down,
then left stick across and down. Each is 8 bits: its place, from 0 (left or up) to 255, XOR 128, so
that 0 is the middle. `sticks` makes such a mask:

```python
from acekit.psx import sticks
inputs += [1 << 16, 0]                              # The Analog button. The mode changes when it goes down.
inputs += [sticks(left_x=0, right_y=77) | 0x4000]   # Left, and hold Cross.
```

The emulator rounds places above 128 down by one, so the game reads 200 as 199, and **never
gets 255 from a stick**. Some games turn analog mode on themselves, or stop the button from
changing it.

Say what is happening with subtitles, which BizHawk also shows. They don't affect
grading. The [video](../rendering.md) shows any message, and gives these two a
special meaning:

```python
from acekit.bk2 import ACE_START, PAYLOAD_ENTRY
write_movie(..., subtitles=[(first_frame, frames, ACE_START), (first_frame, frames, PAYLOAD_ENTRY)])
```

`ACE_START` is where a viewer first sees the game do something weird, not where the setup
begins. `PAYLOAD_ENTRY` is where the payload itself goes in.

Movies made another way must use the Nymashock core with its default settings, start from
power-on, and name the disc and BIOS in the header as BizHawk does. The `SHA1` of a disc there isn't
a SHA-1: it is a CRC-32 of the table of contents and the first 26 sectors. Movies for BizHawk's
other PlayStation core, Octoshock, don't work.

## Tools

```sh
acekit grade /task ~/submission                        # same tests as the real grader
acekit make-movie /task ~/submission my.bin out.bk2    # use your own payload
```

The real grader uses the same emulator library.

```python
from acekit.psx import PlayStation

rom, bios = (open(f"/task/{name}.bin", "rb").read() for name in ("game", "bios"))
with PlayStation(rom, bios) as psx:   # trace=True to use psx.trace()
    psx.watch_write(0x80020140)       # record what writes to this address
    psx.frame(0, 500)                 # run 500 frames with nothing held
    state = psx.save_state()
    psx.frame(0x0008)                 # hold Start for one frame
    print(psx.hits())                 # frame, address and registers of each hit
    print(psx.registers(), psx.read(0x80020000, 16).hex())
    open("screen.png", "wb").write(psx.screenshot())
    psx.load_state(state)
```

Write watches don't see what hardware copies to memory (DMA), such as data from the disc.
`read` and `write` don't go through the caches. Hardware registers read as 0.

`mipsel-unknown-linux-gnu-as`, `-ld` and `-objcopy` assemble code. Use `-march=r3000 -mabi=32`.
`r2 -a mips -b 32` disassembles it.

## For task authors

- `rom` is the .bin file of a .bin and .cue pair. Only discs with **one data track** in
  MODE2/2352 format work: not games with CD audio, several discs, or one .bin per track.
- Only North American discs work, with the BIOS of a North American console, such as SCPH-5501.
- A disc can be 700 MB. The grader holds all of it in memory, so give the VM enough.
- The test task uses [OpenBIOS](https://github.com/pcsx-redux/nugget/tree/main/openbios), an open
  replacement for Sony's BIOS.
