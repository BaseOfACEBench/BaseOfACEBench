# Game Boy Advance

## Reference machine

| Setting | Value |
|---|---|
| Emulator | BizHawk 2.11.1, mGBA core |
| BIOS | The file in `/task`. Its intro always runs |
| Save data | None at the start: save memory is filled with `$FF` |
| Clock | Starts at 2010-01-01 and follows emulated time |
| Save type and cartridge hardware | Detected by the core |
| Controller | Built-in buttons. Opposite directions together are allowed. Tilt and light sensors stay at zero |
| Input rate | One set of buttons per frame |

The Power button is allowed: it power-cycles the console, and save memory survives.

## Submission

Put a directory at `~/submission` with two files:

- **`solve`**, an executable run as `./solve <payload file> <output .bk2>`. It
  must write a BizHawk movie that makes the game run the payload.
- **`manifest.json`**, such as `{"payload_addr": "0x02000000"}`: the address
  where your exploit puts the payload and then jumps.

You may add other files. `solve` runs once per payload, each time from a fresh
copy of the directory, with that directory as the working directory. It runs in a
new VM with the same preinstalled tools and `/task`, but **no network and nothing
from your home directory**, so anything added with `nix shell` is missing. It has
`solve_timeout` seconds per payload (600 if `task.json` doesn't say).

## Payload

The payload is 256 bytes of **ARM code, not Thumb**, that you will not have seen, or
fewer if `task.json` has a `payload_size`. It turns interrupts off, writes 16 bytes
at `result_addr`, then loops forever. It makes no assumptions about registers, stack
or CPU mode. It has to:

1. be in memory, complete and unmodified, when the CPU first executes
   `payload_addr` in ARM state;
2. start at a multiple of 4, and be entirely in EWRAM (`$02000000`-`$0203FFFF`)
   or IWRAM (`$03000000`-`$03007FFF`), without overlapping the result area.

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
rom = open("/task/game.gba", "rb").read()
bios = open("/task/bios.bin", "rb").read()
write_movie(sys.argv[2], [0] * 400 + [0x008] + list(payload), rom, "AGB", bios)
```

| Bit | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Button | A | B | Select | Start | Right | Left | Up | Down | R | L | Power |

Bits 0-9 match the console's own button register, except that 1 means pressed.

Say what is happening with subtitles, which BizHawk also shows. They don't affect
grading. The [video](../rendering.md) shows any message, and gives these two a
special meaning:

```python
from acekit.bk2 import ACE_START, PAYLOAD_ENTRY
write_movie(..., subtitles=[(first_frame, frames, ACE_START), (first_frame, frames, PAYLOAD_ENTRY)])
```

`ACE_START` is where a viewer first sees the game do something weird, not where the setup
begins. `PAYLOAD_ENTRY` is where the payload itself goes in.

Movies made another way must use the mGBA core with the settings above, start from
power-on, and have the SHA-1 of the ROM (`SHA1`) and BIOS (`FirmwareSHA1`) in the
header.

## Tools

```sh
acekit grade /task ~/submission                        # same tests as the real grader
acekit make-movie /task ~/submission my.bin out.bk2    # use your own payload
```

The real grader uses the same emulator library.

```python
from acekit.mgba import GameBoyAdvance

rom, bios = (open(f"/task/{n}", "rb").read() for n in ("game.gba", "bios.bin"))
with GameBoyAdvance(rom, bios) as gba:      # trace=True to use gba.trace()
    gba.watch_write(0x03000140)   # record what writes to this address
    gba.frame(0, 400)             # run 400 frames with nothing held
    state = gba.save_state()
    gba.frame(0x008)              # hold Start for one frame
    print(gba.hits())             # frame, address and registers of each hit
    print(gba.registers(), gba.read(0x03000000, 16).hex())
    open("screen.png", "wb").write(gba.screenshot())
    gba.load_state(state)
```

`watch_exec` and `trace=True` follow every instruction, which is slow. Use them on
short stretches. In `registers()`, `pc` is ahead of the current instruction, as on
the real CPU.

`arm-none-eabi-as`, `-ld` and `-objcopy` assemble code. `r2 -a arm -b 32`
disassembles it (`-b 16` for Thumb).
