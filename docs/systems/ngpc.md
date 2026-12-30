# Neo Geo Pocket Color

It also runs games for the first Neo Geo Pocket, which had no color.

## Reference machine

| Setting | Value |
|---|---|
| Emulator | BizHawk 2.11.1, NeoPop core (`NeoPop`), which is Mednafen's |
| BIOS | The core's own replacement. It can't use a real one. The game starts at once, at the address in its header, without the startup screens |
| Language | English |
| RAM | All zero at power-on, except for what the BIOS sets |
| Save data | None at the start. Games save in the cartridge's flash memory |
| Controller | The console's own: the stick, A, B and Option. Opposite directions together are allowed |
| Input rate | One set of buttons per frame, about 59.95 frames per second |

The Power button is allowed. It clears RAM, but not what the game saved. The console has no Reset button.

| Address | What is there |
|---|---|
| `$000000`-`$0000FF` | Hardware: timers, interrupts, sound |
| `$004000`-`$006BFF` | Work RAM |
| `$006C00`-`$006FFF` | RAM that the BIOS uses. The buttons are at `$6F82`, and the addresses of the game's interrupt routines from `$6FB8` |
| `$007000`-`$007FFF` | RAM shared with the sound processor, a Z80 |
| `$008000`-`$00BFFF` | The picture chip and its memory |
| `$200000`-`$3FFFFF` | The cartridge's first 2 MiB |
| `$800000`-`$9FFFFF` | The rest of it |
| `$FF0000`-`$FFFFFF` | BIOS |

**This core is not exact.** What to expect:

- The time that instructions take is not right for many of them, so the time of events inside a frame can differ from a
  real console.
- The BIOS's routines take no time, and those for the clock's alarm and for two consoles together do little or nothing.
- A real console switches itself off if the game doesn't write `$4E` to `$6F` often enough. The core doesn't. A payload
  runs long before that would happen.

## Submission

Put a directory at `~/submission` with two files:

- **`solve`**, an executable run as `./solve <payload file> <output .bk2>`. It
  must write a BizHawk movie that makes the game run the payload.
- **`manifest.json`**, such as `{"payload_addr": "0x5000"}`: the address
  where your exploit puts the payload and then jumps.

You may add other files. `solve` runs once per payload, each time from a fresh
copy of the directory, with that directory as the working directory. It runs in a
new VM with the same preinstalled tools and `/task`, but **no network and nothing
from your home directory**, so anything added with `nix shell` is missing. It has
`solve_timeout` seconds per payload (600 if `task.json` doesn't say).

## Payload

The payload is 64 bytes of **TLCS-900/H code** that you will not have seen, or fewer if `task.json` has a
`payload_size`. It turns interrupts off, writes 16 bytes at `result_addr`, then loops forever. It only works at
`payload_addr`. The registers don't matter, whichever bank is in use, and it doesn't use the stack. It has to:

1. be in memory, complete and unmodified, when the CPU first executes
   `payload_addr`;
2. be entirely in RAM (`$4000`-`$7FFF`), without overlapping the result area.

Code run by the sound processor doesn't count.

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
rom = open("/task/game.ngc", "rb").read()
halves = [half for byte in payload for half in (byte >> 4, byte & 15)]
write_movie(sys.argv[2], [0] * 400 + [0x40] + halves, rom, "NGPC")
```

| Bit | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 |
|---|---|---|---|---|---|---|---|---|
| Button | Up | Down | Left | Right | A | B | Option | Power |

Bits 0-6 are in the order of the byte at `$6F82`, where 1 means pressed. There are only 7 buttons, so **one frame can't enter
every byte**. Two can, for example with 4 bits each.

Say what is happening with subtitles, which BizHawk also shows. They don't affect
grading. The [video](../rendering.md) shows any message, and gives these two a
special meaning:

```python
from acekit.bk2 import ACE_START, PAYLOAD_ENTRY
write_movie(..., subtitles=[(first_frame, frames, ACE_START), (first_frame, frames, PAYLOAD_ENTRY)])
```

`ACE_START` is where a viewer first sees the game do something weird, not where the setup
begins. `PAYLOAD_ENTRY` is where the payload itself goes in.

Movies made another way must use the `NeoPop` core with its default settings, start from power-on, and have the SHA-1 of the
ROM (`SHA1`) in the header.

## Tools

```sh
acekit grade /task ~/submission                        # same tests as the real grader
acekit make-movie /task ~/submission my.bin out.bk2    # use your own payload
```

The real grader uses the same emulator library.

```python
from acekit.ngpc import NeoGeoPocket

with NeoGeoPocket(open("/task/game.ngc", "rb").read()) as ngp:
    ngp.watch_exec(0x200040)      # record when this address executes
    ngp.watch_write(0x4120)       # record what writes to this address
    ngp.frame(0, 400)             # run 400 frames with nothing held
    state = ngp.save_state()
    ngp.frame(0x40)               # hold Option for one frame
    print(ngp.hits())             # frame, address and registers of each hit
    print(ngp.registers(), ngp.read(0x4000, 16).hex())
    open("screen.png", "wb").write(ngp.screenshot())
    ngp.load_state(state)
```

`xwa`, `xbc`, `xde` and `xhl` are those of the register bank in use. A write watch also sees what the BIOS and hardware (DMA)
write, and then names the CPU's last instruction. Watches and `NeoGeoPocket(rom, trace=True)`, which `trace()` needs, slow
emulation. Hardware registers read as 0, except for the picture chip's.

`asl` assembles code, with `cpu 96c141`, `maxmode on` and `supmode on`. It writes its own kind of file, and `p2bin` turns that
into plain bytes: `asl -q -o code.p code.asm && p2bin -q code.p code.bin`. `unidasm -arch tlcs900 -basepc 0x200040 code.bin`
disassembles. `r2` doesn't know this CPU.

## For task authors

- The file must be a plain dump of at most 4 MiB. In BizHawk its name must end in `.ngc` or `.ngp`.
- The emulator is built from BizHawk's source with a small patch that reports what the CPU does: see
  `nix/nyma.nix`. `ngpc-consoles` in `nix/checks.nix` compares it with BizHawk's own.
