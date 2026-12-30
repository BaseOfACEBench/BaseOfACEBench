# Saturn

## Reference machine

| Setting | Value |
|---|---|
| Emulator | BizHawk 2.11.1, Saturnus core (`Saturnus`), which is Mednafen's |
| Console | The one that `task.json` names: `SAT_US` or `SAT_JP` (60 Hz), or `SAT_EU` (50 Hz) |
| BIOS | The file that `task.json` names, at `/task/bios.bin`. It starts first, and loads the game from the disc |
| Discs | The files that `task.json` names in `rom`. The first disc is in the drive at the start, and input can change it |
| Cartridge | One with memory for saving games, blank at the start. A game that the core knows to need another, such as more RAM, gets that |
| Save memory | Blank at the start |
| Clock | Emulated time, from 2010-01-01. The language is English |
| Controllers | A standard pad in each port. Opposite directions together are allowed |
| Input rate | One set of buttons per frame. Also the disc tray |

The Power button is allowed. It clears all RAM. The Reset button is not: in BizHawk, it does nothing.

## Memory

The Saturn has two main processors, both SH-2: big-endian, with instructions of 2 bytes.

| Address | What is there |
|---|---|
| `$00000000`-`$0007FFFF` | BIOS |
| `$00200000`-`$002FFFFF` | Slow RAM (1 MiB) |
| `$05A00000`-`$05AFFFFF` | The sound processor's RAM |
| `$05C00000`-`$05FFFFFF` | The two picture chips, with their RAM and registers |
| `$06000000`-`$060FFFFF` | Fast RAM (1 MiB), repeated until `$07FFFFFF`. The program from the disc starts here |

With `$20000000` added, an address goes past the processor's cache.

## The caches

Each processor has a cache of 4 KiB for code and data. It doesn't notice when the other processor or hardware changes memory. **The
emulator does this for data only.** For nearly every game, instructions always come from memory as it is now. On a real console,
if you overwrite code that ran recently, the processor can still run the old code. So prefer memory that never held code.

What a processor writes goes to memory at once, and to its own cache if that has the address.

The instruction after most jumps and branches runs before the jump.

## Submission

Put a directory at `~/submission` with two files:

- **`solve`**, an executable run as `./solve <payload file> <output .bk2>`. It
  must write a BizHawk movie that makes the game run the payload.
- **`manifest.json`**, such as `{"payload_addr": "0x06080000"}`: the address
  where your exploit puts the payload and then jumps.

You may add other files. `solve` runs once per payload, each time from a fresh
copy of the directory, with that directory as the working directory. It runs in a
new VM with the same preinstalled tools and `/task`, but **no network and nothing
from your home directory**, so anything added with `nix shell` is missing. It has
`solve_timeout` seconds per payload (600 if `task.json` doesn't say).

## Payload

The payload is 256 bytes of **SH-2 code** that you will not have seen, or fewer if
`task.json` has a `payload_size`. It turns interrupts off, writes 16 bytes at
`result_addr`, then loops forever. It makes no assumptions about registers or stack. Either of the two
processors can run it. It has to:

1. be in memory, complete and unmodified, when a processor first executes `payload_addr`;
2. start at a multiple of 4, and be entirely in fast RAM (`$06000000`-`$060FFFFF`) or slow RAM
   (`$00200000`-`$002FFFFF`), without overlapping the result area.

Jumping to any copy counts, such as the one at `$26000000`, but write the address in the manifest as above. Code run by the sound
processor or the DSPs doesn't count.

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
from acekit.task import Task

payload = open(sys.argv[1], "rb").read()
task = Task.load("/task")
write_movie(sys.argv[2], [0] * 900 + [0x0008] + list(payload), task.rom, task.console, task.bios)
```

| Bit | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12 | 13-25 | 26 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Button | B | C | A | Start | Up | Down | Left | Right | L | Z | Y | X | R | The same on pad 2 | Power |

These are in the order of the 2 bytes that games usually get for a pad. There, bits 0-7 are the first byte and bits 8-12
the highest 5 bits of the second, and 0 means pressed.

Bit 27 opens the disc tray, and bit 28 closes it with a disc in it. Bits 32-39 are the number of that
disc, counted from 0, or 255 for none:

```python
from acekit.saturn import OPEN_TRAY, insert
inputs += [OPEN_TRAY] + [0] * 60 + [insert(1)]      # Change to the second disc. insert(None) puts none in.
```

Say what is happening with subtitles, which BizHawk also shows. They don't affect
grading. The [video](../rendering.md) shows any message, and gives these two a
special meaning:

```python
from acekit.bk2 import ACE_START, PAYLOAD_ENTRY
write_movie(..., subtitles=[(first_frame, frames, ACE_START), (first_frame, frames, PAYLOAD_ENTRY)])
```

`ACE_START` is where a viewer first sees the game do something weird, not where the setup
begins. `PAYLOAD_ENTRY` is where the payload itself goes in.

Movies made another way must use the `Saturnus` core with its default settings, start from
power-on, and name the disc and BIOS in the header as BizHawk does. The `SHA1` there is the MD5 of the first disc's first 512
sectors.

## Tools

```sh
acekit grade /task ~/submission                        # same tests as the real grader
acekit make-movie /task ~/submission my.bin out.bk2    # use your own payload
```

The real grader uses the same emulator library.

```python
from acekit.task import Task

with Task.load("/task").open() as sat:
    sat.watch_write(0x06080140)       # record what writes to this address
    sat.frame(0, 900)                 # run 900 frames with nothing held
    state = sat.save_state()
    sat.frame(0x0008)                 # hold Start for one frame
    print(sat.hits())                 # frame, address and registers of each hit
    print(sat.registers(), sat.read(0x06080000, 16).hex())
    open("screen.png", "wb").write(sat.screenshot())
    sat.load_state(state)
```

`cpu` in a hit is 0 for the first processor and 1 for the second. In a trace, the second one's addresses have their lowest bit set.
`registers()` is about the first. Its `pc` is where the processor fetches instructions, a little after the one that it runs.

Write watches don't see what hardware copies to memory (DMA), such as data from the disc. For a trace of the last instructions, use
`Saturn(task.rom, task.bios, task.console, trace=True)` from `acekit.saturn`, and `sat.trace()`. `read` sees memory, not the
caches. Hardware registers read as 0.

`sh-elf-as --big --isa=sh2`, `sh-elf-ld` and `sh-elf-objcopy` assemble code. `sh-elf-objdump -D -b binary -m sh2 -EB` disassembles it.

## For task authors

- `rom` is the `.cue` file, and `files` lists the others, as on [the PlayStation's page](psx.md#for-task-authors). Tracks must
  have 2352 bytes per sector.
- `console` must fit the first disc's region. The core picks the console by the disc, and refuses to start if it needs another BIOS.
- BizHawk recommends these BIOS files:

  | Console | Version | SHA-1 |
  |---|---|---|
  | `SAT_JP` | 1.01 | `df94c5b4d47eb3cc404d88b33a8fda237eaf4720` |
  | `SAT_US`, `SAT_EU` | 1.00 | `faa8ea183a6d7bbe5d4e03bb1332519800d3fbc3` |

- Games that need the ROM cartridges of The King of Fighters '95 or Ultraman are not supported, and neither are arcade games.
- The test task has [a tiny BIOS of our own](../../tasks/saturn/cd/bios.s), which only starts programs that don't use the BIOS's
  routines. To test with the real one, see [Supplying a ROM and BIOS](../runs.md#supplying-a-rom-and-bios).
- The emulator is built from BizHawk's source with a small patch that reports what the processors do: see `nix/nyma.nix`. Building
  it takes about 15 minutes.
- No second emulator checks a solve.
