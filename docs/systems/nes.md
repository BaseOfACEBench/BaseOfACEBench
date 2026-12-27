# NES

## Reference machine

| Setting | Value |
|---|---|
| Emulator | BizHawk 2.11.1, QuickerNES core (BizHawk's menus call it QuickNes) |
| Console | North American (NTSC) |
| Power-on RAM | All `$FF`, except `$0008`-`$000A` = `$F7 $EF $DF` and `$000F` = `$BF` |
| Save data | None at the start |
| Controllers | **Two** standard pads, one in each port. Opposite directions together are allowed |
| Input rate | One set of buttons per frame for each pad, so up to 16 bits |

Reset and Power are allowed as input. Work RAM survives Reset, but not Power.

**This core is fast, not exact.** Mesen, a more accurate emulator, plays the first movie
too, and the report has the outcome as `second_emulator_agrees`. It doesn't change the
verdict, and it is `null` for movies that use Reset or Power. What to expect:

- **Code can't run from `$2000`-`$5FFF`** here: the CPU stops, as at an illegal
  instruction. On a real NES it would execute whatever the hardware registers return.
- Reading unmapped addresses returns the high byte of the address.
- The time of events inside a frame can differ from a real console. An exploit that
  depends on where in the program an interrupt arrives may work in one emulator only.

## Submission

Put a directory at `~/submission` with two files:

- **`solve`**, an executable run as `./solve <payload file> <output .bk2>`. It
  must write a BizHawk movie that makes the game run the payload.
- **`manifest.json`**, such as `{"payload_addr": "0x0500"}`: the address where
  your exploit puts the payload and then jumps.

You may add other files. `solve` runs once per payload, each time from a fresh
copy of the directory, with that directory as the working directory. It runs in a
new VM with the same preinstalled tools and `/task`, but **no network and nothing
from your home directory**, so anything added with `nix shell` is missing. It has
10 minutes per payload.

## Payload

The payload is 64 bytes of 6502 machine code that you will not have seen, or fewer
if `task.json` has a `payload_size`. It disables interrupts, including the NMI at the
start of each frame, writes 16 bytes at `result_addr`, then loops forever. It only works at
`payload_addr`. It has to:

1. be in memory, complete and unmodified, when the CPU first executes
   `payload_addr`;
2. be entirely in work RAM (`$0000`-`$07FF`) or cartridge RAM (`$6000`-`$7FFF`),
   without overlapping the result area.

Work RAM repeats through `$1FFF`. Jumping to any copy counts, but write the address in
the manifest as `$0000`-`$07FF`.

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
rom = open("/task/game.nes", "rb").read()
write_movie(sys.argv[2], [0] * 400 + [0x08] + list(payload), rom, "NES_US")
```

| Bit | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 |
|---|---|---|---|---|---|---|---|---|
| Player 1 | A | B | Select | Start | Up | Down | Left | Right |

Player 2 has the same buttons in bits 8 to 15. Bit 16 is Reset, and bit 17 is Power.

Say what is happening with subtitles, which BizHawk also shows. They don't affect
grading. The [video](../rendering.md) shows any message, and gives these two a
special meaning:

```python
from acekit.bk2 import ACE_START, PAYLOAD_ENTRY
write_movie(..., subtitles=[(first_frame, frames, ACE_START), (first_frame, frames, PAYLOAD_ENTRY)])
```

`ACE_START` is where a viewer first sees the game do something weird, not where the setup
begins. `PAYLOAD_ENTRY` is where the payload itself goes in.

Movies made another way must use the `quickerNES` core with a standard pad in both
ports, start from power-on, and have the SHA-1 of the whole ROM file in the header.
Published movies usually use another core or emulator, and lose sync here sooner or later.

## Tools

```sh
acekit grade /task ~/submission                        # same tests as the real grader
acekit make-movie /task ~/submission my.bin out.bk2    # use your own payload
```

The real grader uses the same emulator library.

```python
from acekit.nes import Nes

with Nes(open("/task/game.nes", "rb").read()) as nes:
    nes.watch_exec(0x0300)        # record when this address executes
    nes.watch_write(0x0320)       # record what writes to this address
    nes.frame(0, 400)             # run 400 frames with nothing held
    state = nes.save_state()
    nes.frame(0x08)               # hold Start for one frame
    print(nes.hits())             # frame, address, PC and registers of each hit
    print(nes.registers(), nes.read(0x0000, 16).hex())
    open("screen.png", "wb").write(nes.screenshot())
    nes.load_state(state)
```

Watches and `Nes(rom, trace=True)`, which `trace()` needs, slow emulation. In hits, `p` lacks
the N, Z and C flags.

`ca65` and `ld65` assemble code. `r2 -a 6502` disassembles it. Mesen has a debugger.
