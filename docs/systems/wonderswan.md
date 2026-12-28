# WonderSwan and WonderSwan Color

## Reference machine

| Setting | Value |
|---|---|
| Emulator | BizHawk 2.11.1, Cygne core (based on Mednafen's) |
| Console | Set per task: `WS` (WonderSwan) or `WSC` (WonderSwan Color) |
| Boot ROM | None. The game starts at once, at `FFFF:0000`, with the hardware registers set as if one had run |
| Power-on RAM | All zero, except 8 bytes at `$075AC` |
| Save data | None at the start |
| Owner's data | BizHawk's defaults, such as the name `Lady Ashelia` |
| Clock | Emulated time, from 2010-01-01 |
| Controller | The console's own 11 buttons. Opposite directions together are allowed |
| Input rate | One set of buttons per frame, about 75.47 frames per second |

The Power button is allowed: it power-cycles the console, and save data survives.

**Addresses are physical** everywhere here: segment * 16 + offset, 20 bits.

| Address | What is there |
|---|---|
| `$00000`-`$03FFF` | Work RAM |
| `$04000`-`$0FFFF` | More work RAM, on the Color only |
| `$10000`-`$1FFFF` | The cartridge's RAM, if it has any: the part that is switched in |
| `$20000`-`$FFFFF` | The cartridge's ROM: the parts that are switched in |

**This core is not exact.** What to expect:

- It gives a `WS` the 64 KiB of the Color. A real one has only the first 16 KiB. The grader
  refuses a payload in the part that a real one doesn't have, but nothing stops the rest of an exploit from
  using it. Such an exploit fails on a real console.
- A real Color only has more than 16 KiB while the game uses its color mode. Here it always has.
- Waiting for the bus and reading instructions ahead aren't emulated, so the time of events inside a
  frame can differ from a real console.

## Submission

Put a directory at `~/submission` with two files:

- **`solve`**, an executable run as `./solve <payload file> <output .bk2>`. It
  must write a BizHawk movie that makes the game run the payload.
- **`manifest.json`**, such as `{"payload_addr": "0x01800"}`: the physical address where
  your exploit puts the payload and then jumps.

You may add other files. `solve` runs once per payload, each time from a fresh
copy of the directory, with that directory as the working directory. It runs in a
new VM with the same preinstalled tools and `/task`, but **no network and nothing
from your home directory**, so anything added with `nix shell` is missing. It has
10 minutes per payload.

## Payload

The payload is 64 bytes of machine code for the V30MZ, which runs 80186 code. You will not have seen it.
It can be shorter if `task.json` has a `payload_size`. It disables interrupts, writes 16 bytes at
`result_addr`, then loops forever. It only works at `payload_addr`. You can jump to it with any segment and
offset that make this address, and the other registers don't matter. It has to:

1. be in memory, complete and unmodified, when the CPU first executes
   `payload_addr`;
2. be entirely in work RAM (`$00000`-`$03FFF`, or to `$0FFFF` on a `WSC`) or in the cartridge's RAM
   (`$10000`-`$1FFFF`), without overlapping the result area.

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
rom = open("/task/game.ws", "rb").read()
write_movie(sys.argv[2], [0] * 400 + [0x100] + list(payload), rom, "WS")    # or "WSC", as in task.json
```

| Bit | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Button | X1 | X2 | X3 | X4 | Y1 | Y2 | Y3 | Y4 | Start | A | B |

With the console level, 1 is up, 2 right, 3 down and 4 left. Bit 22 is Power.

**Some games are played with the console upright,** and then these buttons are bits 11 to 21, in the same
order: use `mask << 11`. The first 11 bits do nothing in such a game, and the second 11 do nothing in the others.
`acekit.wonderswan.upright(rom)` says which kind a game is. This is how BizHawk's movies work. BizHawk also has
a Rotate button to switch between the two. It isn't a button of the console, so movies can't use it.

Say what is happening with subtitles, which BizHawk also shows. They don't affect
grading. The [video](../rendering.md) shows any message, and gives these two a
special meaning:

```python
from acekit.bk2 import ACE_START, PAYLOAD_ENTRY
write_movie(..., subtitles=[(first_frame, frames, ACE_START), (first_frame, frames, PAYLOAD_ENTRY)])
```

`ACE_START` is where a viewer first sees the game do something weird, not where the setup
begins. `PAYLOAD_ENTRY` is where the payload itself goes in.

Movies made another way must use the `Cygne/Mednafen` core with the settings above, start
from power-on, and have the SHA-1 of the whole ROM file in the header. BizHawk emulates a Color unless
told otherwise.

## Tools

```sh
acekit grade /task ~/submission                        # same tests as the real grader
acekit make-movie /task ~/submission my.bin out.bk2    # use your own payload
```

The real grader uses the same emulator library.

```python
from acekit.wonderswan import WonderSwan

with WonderSwan(open("/task/game.ws", "rb").read(), "WS") as ws:    # or "WSC"
    ws.watch_exec(0xF0123)        # record when this address executes
    ws.watch_write(0x01120)       # record what the CPU writes to this address
    ws.frame(0, 400)              # run 400 frames with nothing held
    state = ws.save_state()
    ws.frame(0x100)               # hold Start for one frame
    print(ws.hits())              # frame, address, and registers of each hit
    print(ws.registers(), ws.read(0x01000, 16).hex())
    open("screen.png", "wb").write(ws.screenshot())
    ws.load_state(state)
```

`pc` is the physical address of an instruction, and `cs` and `ip` its two parts. Registers have the names that x86
assemblers use, not NEC's: `ax` is AW, `es` is DS1 and `ds` is DS0, for example. Watches and
`WonderSwan(rom, console, trace=True)`, which `trace()` needs, slow emulation. An instruction with prefixes
appears in a trace once for each prefix and once for the rest. Copies made by hardware (DMA) don't trigger a watch.

`nasm` assembles code: start with `cpu 186` and `bits 16`. `r2 -a x86 -b 16` disassembles it.
