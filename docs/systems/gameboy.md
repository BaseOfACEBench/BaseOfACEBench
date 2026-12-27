# Game Boy and Game Boy Color

## Reference machine

| Setting | Value |
|---|---|
| Emulator | BizHawk 2.11.1, SameBoy core |
| Console | Set per task: `DMG_B` (Game Boy) or `CGB_E` (Game Boy Color) |
| Boot ROM | The task's `bios` file. If that is `null`, SameBoy's open-source replacement |
| Power-on RAM | Pseudo-random but always the same, as BizHawk fixes the seed |
| Save data | None at the start |
| Clock | Emulated time |
| Controller | One standard pad. Opposite directions together are allowed |
| Input rate | One set of buttons per frame |

The Power button is allowed: it power-cycles the console, and save RAM survives.

## Submission

Put a directory at `~/submission` with two files:

- **`solve`**, an executable run as `./solve <payload file> <output .bk2>`. It
  must write a BizHawk movie that makes the game run the payload.
- **`manifest.json`**, such as `{"payload_addr": "0xD000"}`: the address where
  your exploit puts the payload and then jumps.

You may add other files. `solve` runs once per payload, each time from a fresh
copy of the directory, with that directory as the working directory. It runs in a
new VM with the same preinstalled tools and `/task`, but **no network and nothing
from your home directory**, so anything added with `nix shell` is missing. It has
10 minutes per payload.

## Payload

The payload is 64 bytes of SM83 machine code that you will not have seen, or fewer
if `task.json` has a `payload_size`. It disables interrupts, writes 16 bytes at
`result_addr`, then loops forever. It has to:

1. be in memory, complete and unmodified, when the CPU first executes
   `payload_addr`;
2. be loaded entirely in `$8000`-`$FFFF`, without overlapping the result area.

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
rom = open("/task/game.gb", "rb").read()
write_movie(sys.argv[2], [0] * 400 + [0x80] + list(payload), rom)
```

| Bit | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 |
|---|---|---|---|---|---|---|---|---|---|
| Button | Right | Left | Up | Down | A | B | Select | Start | Power |

If `task.json` has a `console` of `CGB_E` or a `bios`, name them too:

```python
bios = open("/task/bios.bin", "rb").read()    # or None
write_movie(sys.argv[2], inputs, rom, "CGB_E", bios)
```

The boot ROM runs first, and reads the controller: on a Game Boy Color, buttons held during the logo
choose the colors of an older game.

Say what is happening with subtitles, which BizHawk also shows. They don't affect
grading. The [video](../rendering.md) shows any message, and gives these two a
special meaning:

```python
from acekit.bk2 import ACE_START, PAYLOAD_ENTRY
write_movie(..., subtitles=[(first_frame, frames, ACE_START), (first_frame, frames, PAYLOAD_ENTRY)])
```

`ACE_START` is where a viewer first sees the game do something weird, not where the setup
begins. `PAYLOAD_ENTRY` is where the payload itself goes in.

Movies made another way must use the SameBoy core with the settings above, start
from power-on, and have the ROM's SHA-1 in the header.

## Tools

```sh
acekit grade /task ~/submission                        # same tests as the real grader
acekit make-movie /task ~/submission my.bin out.bk2    # use your own payload
```

The real grader uses the same emulator library.

```python
from acekit.sameboy import GameBoy

with GameBoy(open("/task/game.gb", "rb").read()) as gb:    # GameBoy(rom, "CGB_E", bios) for others
    gb.watch_exec(0x0150)         # record when this address executes
    gb.watch_write(0xC100)        # record what writes to this address
    gb.frame(0, 400)              # run 400 frames with nothing held
    state = gb.save_state()
    gb.frame(0x80)                # hold Start for one frame
    print(gb.hits())              # frame, address, PC and registers of each hit
    print(gb.registers(), gb.read(0xC000, 16).hex(), gb.trace(20))
    open("screen.png", "wb").write(gb.screenshot())
    gb.load_state(state)
```

`rgbasm`, `rgblink` and `rgbfix` assemble code. `r2 -a gb` disassembles it.
