# Genesis and Sega CD

The Sega CD is a CD drive for the Genesis. Both share this page and the system name `genesis`. What only a Sega CD has is
[below](#sega-cd).

## Reference machine

| Setting | Value |
|---|---|
| Emulator | BizHawk 2.11.1, Genesis Plus GX core (`Genplus-gx`) |
| Console | `MD1_US`: North American, 60 Hz. The version register at `$A10001` reads `$A0` |
| Boot ROM | None. The game starts at once, without the "produced by or under license" screen |
| Save data | None at the start: save memory is filled with `$FF` |
| Cartridge hardware | Detected by the core |
| Controller | One 3-button pad in port 1. Port 2 is empty. Opposite directions together are allowed |
| Input rate | One set of buttons per frame |

Work RAM is all zero at power-on. Two console buttons are allowed as input:

| Button | Work RAM | Save memory |
|---|---|---|
| Reset | Survives | Survives |
| Power | Cleared to zero | **Erased**, unlike on the real console. This is how the core works |

## Sega CD

`task.json` names one of these consoles:

| `console` | Machine |
|---|---|
| `SCD_US` | Sega CD, 60 Hz |
| `SCD_JP` | Mega-CD, the same for Japan, 60 Hz |
| `SCD_EU` | Mega-CD for Europe, 50 Hz |

The BIOS starts first, from `/task/bios.bin`. It waits for Start, and then loads the game from the disc. The save memory in the drive
is empty but formatted, and there is no cartridge.

The drive has a 68000 of its own, which reads the disc. **Addresses here are always those of the first 68000**, the one that the
Genesis has too:

| Address | What is there |
|---|---|
| `$000000`-`$01FFFF` | BIOS |
| `$020000`-`$03FFFF` | A part of the second processor's RAM (512 KiB in all), while the first has stopped that processor |
| `$200000`-`$23FFFF` | The RAM that they share, while the first one has it, or half of it |
| `$A12000`-`$A1202F` | The drive's registers |
| `$FF0000`-`$FFFFFF` | Work RAM. The program from the disc starts here |

A payload can be in any of the three kinds of RAM, but **the first processor has to run it**. Code run by the second one doesn't count,
and watches and traces don't show it. `read` gives `$FF` for RAM that is not switched in.

The disc is made of the files that `task.json` names in `rom`. The `.cue` file says what is in the `.bin` files. Use
`Task.load("/task").rom` where functions take a `rom`, and give them the BIOS too:

```python
from acekit.bk2 import write_movie
from acekit.genesis import NEXT_DISC, PREVIOUS_DISC, SegaCd
from acekit.task import Task

task = Task.load("/task")
scd = SegaCd(task.rom, task.bios, task.console)
write_movie("out.bk2", inputs, task.rom, task.console, task.bios)
inputs += [PREVIOUS_DISC] + [0] * 60 + [NEXT_DISC]      # Take the first disc out, and put it back.
```

These two are bits 10 and 11 of an input mask. Each press changes to the disc before or after. Before the first one, the drive is empty.

Power clears all RAM. It also fills the drive's save memory with zeros, unlike on the real console, so afterwards that is not even
formatted. In BizHawk's movies, the `SHA1` of a disc is the MD5 of its first 512 sectors, and
the header also names the BIOS.

## Submission

Put a directory at `~/submission` with two files:

- **`solve`**, an executable run as `./solve <payload file> <output .bk2>`. It
  must write a BizHawk movie that makes the game run the payload.
- **`manifest.json`**, such as `{"payload_addr": "0xFF8000"}`: the address
  where your exploit puts the payload and then jumps.

You may add other files. `solve` runs once per payload, each time from a fresh
copy of the directory, with that directory as the working directory. It runs in a
new VM with the same preinstalled tools and `/task`, but **no network and nothing
from your home directory**, so anything added with `nix shell` is missing. It has
`solve_timeout` seconds per payload (600 if `task.json` doesn't say).

## Payload

The payload is 256 bytes of **68000 code** that you will not have seen, or fewer if
`task.json` has a `payload_size`. It turns interrupts off, writes 16 bytes at
`result_addr`, then loops forever. It makes no assumptions about registers or stack,
but the CPU must be in supervisor mode, as it is in nearly every game. It has to:

1. be in memory, complete and unmodified, when the 68000 first executes
   `payload_addr`;
2. start at an even address, and be entirely in work RAM (`$FF0000`-`$FFFFFF`), or in the RAM that a
   [Sega CD](#sega-cd) adds, without overlapping the result area.

Work RAM repeats through `$E00000`-`$FFFFFF`. Jumping to any copy counts, but write
the address in the manifest as `$FFxxxx`. Code run by the sound processor, the Z80,
doesn't count.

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
rom = open("/task/game.gen", "rb").read()
write_movie(sys.argv[2], [0] * 400 + [0x080] + list(payload), rom, "MD1_US")
```

| Bit | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 |
|---|---|---|---|---|---|---|---|---|---|---|
| Button | Up | Down | Left | Right | B | C | A | Start | Reset | Power |

Bits 0-7 are in the order most games use for their own copy of the pad, where 1
usually means pressed.

Say what is happening with subtitles, which BizHawk also shows. They don't affect
grading. The [video](../rendering.md) shows any message, and gives these two a
special meaning:

```python
from acekit.bk2 import ACE_START, PAYLOAD_ENTRY
write_movie(..., subtitles=[(first_frame, frames, ACE_START), (first_frame, frames, PAYLOAD_ENTRY)])
```

`ACE_START` is where a viewer first sees the game do something weird, not where the setup
begins. `PAYLOAD_ENTRY` is where the payload itself goes in.

Movies made another way must use the Genplus-gx core with the settings above, start
from power-on, and have the SHA-1 of the ROM (`SHA1`) in the header. BizHawk's own
defaults differ, so set the region to USA and the right port to nothing.

## Tools

```sh
acekit grade /task ~/submission                        # same tests as the real grader
acekit make-movie /task ~/submission my.bin out.bk2    # use your own payload
```

The real grader uses the same emulator library.

```python
from acekit.genesis import Genesis

rom = open("/task/game.gen", "rb").read()
with Genesis(rom) as gen:             # trace=True to use gen.trace()
    gen.watch_write(0xFF0140)         # record what writes to this address
    gen.frame(0, 400)                 # run 400 frames with nothing held
    state = gen.save_state()
    gen.frame(0x080)                  # hold Start for one frame
    print(gen.hits())                 # frame, address and registers of each hit
    print(gen.registers(), gen.read(0xFF0000, 16).hex())
    open("screen.png", "wb").write(gen.screenshot())
    gen.load_state(state)
```

Watches and traces follow the 68000 only, not the Z80. A write watch also reports writes that start up to 3 bytes earlier, as
the core doesn't say how long a write is. `read` sees memory as the 68000 does.
Hardware registers read as `$FF`.

`m68k-unknown-linux-gnu-as`, `-ld` and `-objcopy` assemble code. Use `-m68000`.
`r2 -a m68k` disassembles it.

## For task authors

- For a Sega CD game, `rom` is the `.cue` file, and `files` lists the `.bin` files, as on
  [the PlayStation's page](psx.md#for-task-authors). Tracks must have 2352 bytes per sector. `console` must fit the disc's region, or
  the BIOS refuses it. BizHawk recommends these BIOS files:

  | Console | Version | SHA-1 |
  |---|---|---|
  | `SCD_US` | 1.10 | `f4f315adcef9b8feb0364c21ab7f0eaf5457f3ed` |
  | `SCD_JP` | 1.00p | `4846f448160059a7da0215a5df12ca160f26dd69` |
  | `SCD_EU` | 1.00 | `f891e0ea651e2232af0c5c4cb46a0cae2ee8f356` |

- The Sega CD test task has [a tiny BIOS of our own](../../tasks/genesis/cd/bios.s), which only starts programs that don't use the
  BIOS's routines. To test with a real one, see [Supplying a ROM and BIOS](../runs.md#supplying-a-rom-and-bios).
- The Sega CD's emulator is built from BizHawk's source with a small patch, so that it reports only the first processor: see
  `nix/gpgx.nix`.

- Use a plain dump, not an interleaved `.smd` file, which BizHawk converts before it
  hashes and runs the game.
- BizHawk turns save memory on for a few games whose header doesn't ask for it, and
  this library doesn't: see `sram=1` in its `gamedb_sega_md.txt`. Don't use those games.
