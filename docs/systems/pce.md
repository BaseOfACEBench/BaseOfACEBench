# PC Engine, TurboGrafx-16 and SuperGrafx

The PC Engine was sold in North America as the TurboGrafx-16. The SuperGrafx is a PC Engine with more RAM and a second
picture chip. All three share this page and the system name `pce`. Games are on HuCards, or with a CD drive, on discs.

## Reference machine

| Setting | Value |
|---|---|
| Emulator | BizHawk 2.11.1, TurboNyma core (`TurboNyma`), which is Mednafen's |
| Console | Set per task: see below |
| BIOS | HuCards need none, and start at once, at the address in `$FFFE`. Games on CD start through the System Card that `task.json` names: see [below](#games-on-cd) |
| RAM | All zero at power-on. A real console's is not predictable |
| Save memory | Blank at the start, and only for the games that BizHawk knows to use it |
| HuCard hardware | Detected by the core |
| Controllers | A multitap with five standard pads: directions, I, II, Select and Run. Opposite directions together are allowed |
| Input rate | One set of buttons per frame |

| `console` | Machine | RAM |
|---|---|---|
| `TG16` | TurboGrafx-16 | 8 KiB |
| `PCE` | PC Engine | 8 KiB |
| `SGX` | SuperGrafx, which also runs PC Engine games | 32 KiB |
| `TG16_CD` | TurboGrafx-16 with a CD drive | 8 KiB, and [more](#games-on-cd) |
| `PCE_CD` | PC Engine with a CD drive | The same |

`TG16` and `PCE` behave the same here, and so do the two with a CD drive. A real one tells the game which it is in bit 6 of port `$1000`, but this core
always says TurboGrafx-16.

A frame has 263 lines, or 262 if the game asks for that, so there are 59.83 or 60.05 per second.

The Power button is allowed. It clears RAM, but not save memory. These consoles have no Reset button. Many games start again
when Run and Select are held together. That is allowed, as it is the game that does it.

## Memory

The CPU, a HuC6280, is like the NES's 6502 with more instructions. It sees 64 KiB in 8 pages of 8 KiB. A register for
each page, `mpr0` to `mpr7`, says what is there. The game sets them with `tam`.

| Value | What is there |
|---|---|
| `$00`-`$7F` | The HuCard |
| `$F7` | Save memory (2 KiB), if the game has it |
| `$F8`-`$FB` | RAM. The SuperGrafx has 4 different parts. On the others, it is the same 8 KiB four times |
| `$FF` | The hardware: the picture chips, sound, timer and pads |

Almost every game has the hardware at `$0000`, RAM at `$2000`-`$3FFF` and the first part of the HuCard at `$E000`. The CPU's zero page is
always at `$2000`-`$20FF`, and its stack at `$2100`-`$21FF`.

**All addresses here are the CPU's own, of 16 bits.** So the payload has to be where the manifest says with the pages as
they are when it runs, and it writes its result through them too. Reading the result also goes through them. If your exploit
runs with other pages than usual, set them back before the payload starts.

Interrupts go through `$FFF6`-`$FFFF`. There are no non-maskable ones, so `sei` stops them all.

## Games on CD

The console has a drive, a System Card 3.0 and the RAM of an Arcade Card. The card starts first, from `/task`. It waits for Run, and
then loads the game. What there is, by the value of the page register:

| Value | What is there |
|---|---|
| `$00`-`$1F` | The System Card. Its routines are at `$E000`, where games usually leave it |
| `$40`-`$43` | Windows to the Arcade Card's 2 MiB |
| `$68`-`$7F` | 192 KiB of RAM, on the card |
| `$80`-`$87` | 64 KiB of RAM, in the drive |
| `$F7` | Save memory (2 KiB), empty but formatted |
| `$F8`-`$FB` | The console's 8 KiB of RAM |
| `$FF` | The hardware. The drive and its sound are at `$1800`-`$180F` |

So **the game's code is in RAM**, usually from `$4000`, and an exploit can change it.

The disc is made of the files that `task.json` names in `rom`. The `.cue` file says what is in the `.bin` files. Use
`Task.load("/task").rom` where functions take a `rom`, and give them the System Card too:

```python
from acekit.bk2 import write_movie
from acekit.pce import OPEN_TRAY, PcEngine, insert
from acekit.task import Task

task = Task.load("/task")
pce = PcEngine(task.rom, task.console, bios=task.bios)
write_movie("out.bk2", inputs, task.rom, task.console, task.bios)
inputs += [OPEN_TRAY] + [0] * 60 + [insert(0)]      # Take the disc out and put it back. insert(None) puts none in.
```

Bit 41 of an input mask opens the drive, and bit 42 closes it with a disc in it: the one whose number, counted from 0, is in
bits 48-55, or none if they are 255.

## Submission

Put a directory at `~/submission` with two files:

- **`solve`**, an executable run as `./solve <payload file> <output .bk2>`. It
  must write a BizHawk movie that makes the game run the payload.
- **`manifest.json`**, such as `{"payload_addr": "0x3000"}`: the address
  where your exploit puts the payload and then jumps.

You may add other files. `solve` runs once per payload, each time from a fresh
copy of the directory, with that directory as the working directory. It runs in a
new VM with the same preinstalled tools and `/task`, but **no network and nothing
from your home directory**, so anything added with `nix shell` is missing. It has
`solve_timeout` seconds per payload (600 if `task.json` doesn't say).

## Payload

The payload is 64 bytes of **HuC6280 code** that you will not have seen, or fewer if `task.json` has a
`payload_size`. It turns interrupts off, writes 16 bytes at `result_addr`, then loops forever. It only works at
`payload_addr`. The registers don't matter, apart from the pages, and it doesn't use the stack. It has to:

1. be in memory, complete and unmodified, when the CPU first executes
   `payload_addr`;
2. not overlap the result area.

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
rom = open("/task/game.pce", "rb").read()
write_movie(sys.argv[2], [0] * 400 + [0x008] + list(payload), rom, "PCE")    # the console in task.json
```

| Bit | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8-39 | 40 |
|---|---|---|---|---|---|---|---|---|---|---|
| Button | I | II | Select | Run | Up | Right | Down | Left | The same on pads 2 to 5, 8 bits each | Power |

A game reads a pad from the low half of port `$1000`: the directions first, and then the buttons. The port has 0 where a button is
pressed, and most games turn that around for their own copy. Many put the directions in the high half, which gives the byte above,
so one pad can enter any byte in one frame.

Only some games read more than one pad. The pads with 3 or 6 buttons are not there.

Say what is happening with subtitles, which BizHawk also shows. They don't affect
grading. The [video](../rendering.md) shows any message, and gives these two a
special meaning:

```python
from acekit.bk2 import ACE_START, PAYLOAD_ENTRY
write_movie(..., subtitles=[(first_frame, frames, ACE_START), (first_frame, frames, PAYLOAD_ENTRY)])
```

`ACE_START` is where a viewer first sees the game do something weird, not where the setup
begins. `PAYLOAD_ENTRY` is where the payload itself goes in.

Movies made another way must use the `TurboNyma` core, which is BizHawk's default for these consoles, with its default
settings, start from power-on, and have the SHA-1 of the ROM (`SHA1`) in the header. For a disc, that is the MD5 of the first
512 sectors of the first data track, as BizHawk writes it, and the header also names the System Card.

To play a movie in BizHawk for `SGX`, the ROM's name must end in `.sgx`. For the others it must end in `.pce`.

## Tools

```sh
acekit grade /task ~/submission                        # same tests as the real grader
acekit make-movie /task ~/submission my.bin out.bk2    # use your own payload
```

The real grader uses the same emulator library.

```python
from acekit.pce import PcEngine

with PcEngine(open("/task/game.pce", "rb").read(), "PCE") as pce:    # or "TG16" or "SGX"
    pce.watch_exec(0xE000)        # record when this address executes
    pce.watch_write(0x2220)       # record what the CPU writes to this address
    pce.frame(0, 400)             # run 400 frames with nothing held
    state = pce.save_state()
    pce.frame(0x008)              # hold Run for one frame
    print(pce.hits())             # frame, address and registers of each hit
    print(pce.registers(), pce.read(0x2000, 16).hex())
    open("screen.png", "wb").write(pce.screenshot())
    pce.load_state(state)
```

Games switch pages, so the same address can be different code or data at different times. The `mpr` registers of a hit tell which.
`read` and `write` use the pages as they are at the moment. Watches and `PcEngine(rom, console, trace=True)`,
which `trace()` needs, slow emulation.

`ca65` assembles code, with `.setcpu "HuC6280"`. It takes `sta $0000` to mean the zero page, so write `sta a:$0000` for the
hardware there. `da65 --cpu HuC6280 --start-addr 0xE000 code.bin` disassembles it.

## For task authors

- For a game on CD, `rom` is the `.cue` file, and `files` lists the `.bin` files, as on
  [the PlayStation's page](psx.md#for-task-authors). Tracks must have 2352 bytes per sector: `AUDIO`, `MODE1/2352` or `MODE2/2352`.
- `bios` is the System Card 3.0, of 256 KiB. BizHawk recommends the Japanese one, with SHA-1
  `79f5ff55dd10187c7fd7b8daab0b3ffbd1f56a2c`. The American one works too. It can matter to games, so choose the one of the
  game's region. Many copies of the American one have the bits of each byte in reverse, as on the card itself. The emulator refuses
  those, and BizHawk can't use them either. Turn them around first:

  ```sh
  python3 -c 'import sys; sys.stdout.buffer.write(bytes(int(f"{b:08b}"[::-1], 2) for b in sys.stdin.buffer.read()))' < card.pce > turned.pce
  ```

  The right one has the SHA-1 `d02611d99921986147c753df14c7349b31d71950`.
- Games for the Games Express card and SuperGrafx games on CD are not supported.
- The test task on CD has [a tiny System Card of our own](../../tasks/pce/cd/card.s), which only starts games that don't use the
  card's routines. A real card doesn't start the test task, because the disc lacks Hudson's program in its first sector.

- Use a plain dump, without an extra 512 bytes at the start. BizHawk removes those before it hashes the game, and the emulator here
  refuses them.
- The core knows the SuperGrafx games by their checksum. The emulator refuses to start them on another console.
- BizHawk's own list says which games have save memory. It goes by the MD5 of the ROM, so a changed ROM has none.
  Populous and Tsushin Booster have RAM of their own on the HuCard instead.
- The emulator is built from BizHawk's source with a small patch that reports what the CPU does: see
  `nix/nyma.nix`. `pce-consoles` in `nix/checks.nix` compares it with BizHawk's own.
