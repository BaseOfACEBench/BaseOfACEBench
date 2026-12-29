# Master System and Game Gear

The two are nearly the same inside, so they share this page and the system name `sms`.

## Reference machine

| Setting | Value |
|---|---|
| Emulator | BizHawk 2.11.1, Genesis Plus GX core (`Genplus-gx`) |
| Console | Set per task: see below |
| BIOS | None. The game starts at once, at `$0000`, with `sp` at `$DFF0` and the video registers set as if a BIOS had run |
| Save data | None at the start: the cartridge's RAM is filled with `$FF` |
| Cartridge hardware | Detected by the core |
| Controllers | Master System: two standard pads, and the console's Pause button. Game Gear: its own 7 buttons. Opposite directions together are allowed |
| Input rate | One set of buttons per frame |

| `console` | Machine | Frames per second |
|---|---|---|
| `SMS_US` | Master System from outside Japan, 60 Hz | 59.92 |
| `SMS_EU` | The same, 50 Hz | 49.70 |
| `SMS_JP` | Japanese Master System, 60 Hz, with its FM sound chip. Work RAM starts as `$F0` | 59.92 |
| `GG_US` | Game Gear from outside Japan | 59.92 |
| `GG_JP` | Japanese Game Gear | 59.92 |

Work RAM is all zero at power-on, except on `SMS_JP`. A real console's is not predictable. On a Master System, `$C000`
then holds `$A8`, which a BIOS would leave there.

The Power button is allowed. It clears work RAM, and also **erases the cartridge's RAM**, unlike on the real
console. This is how the core works.

**The Reset button is not allowed.** On a real Master System, it is only a button that the game can read. In this core it
restarts the processor instead. A Game Gear has none.

| Address | What is there |
|---|---|
| `$0000`-`$BFFF` | The cartridge's ROM: the parts that are switched in |
| `$8000`-`$BFFF` | The cartridge's RAM instead, if it has any and the game switches it in |
| `$C000`-`$DFFF` | Work RAM |
| `$E000`-`$FFFF` | The same work RAM again. In most games, writes to `$FFFC`-`$FFFF` also switch the cartridge's parts |

## Submission

Put a directory at `~/submission` with two files:

- **`solve`**, an executable run as `./solve <payload file> <output .bk2>`. It
  must write a BizHawk movie that makes the game run the payload.
- **`manifest.json`**, such as `{"payload_addr": "0xC800"}`: the address
  where your exploit puts the payload and then jumps.

You may add other files. `solve` runs once per payload, each time from a fresh
copy of the directory, with that directory as the working directory. It runs in a
new VM with the same preinstalled tools and `/task`, but **no network and nothing
from your home directory**, so anything added with `nix shell` is missing. It has
`solve_timeout` seconds per payload (600 if `task.json` doesn't say).

## Payload

The payload is 64 bytes of **Z80 code** that you will not have seen, or fewer if `task.json` has a
`payload_size`. It turns interrupts off, writes 16 bytes at `result_addr`, then loops forever. It only works at
`payload_addr`. The registers don't matter, and it doesn't use the stack. It has to:

1. be in memory, complete and unmodified, when the CPU first executes
   `payload_addr`;
2. be entirely in work RAM (`$C000`-`$DFFF`) or in the cartridge's RAM (`$8000`-`$BFFF`),
   without overlapping the result area.

Jumping to either copy of work RAM counts, but write the address in the manifest as `$C000`-`$DFFF`.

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
rom = open("/task/game.sms", "rb").read()
write_movie(sys.argv[2], [0] * 400 + [0x010] + list(payload), rom, "SMS_US")    # the console in task.json
```

On the Master System:

| Bit | 0 | 1 | 2 | 3 | 4 | 5 | 6-11 | 12 | 13 |
|---|---|---|---|---|---|---|---|---|---|
| Button | Up | Down | Left | Right | 1 | 2 | The same on the second pad | Pause | Power |

Bits 0-7 are in the order of port `$DC`, and bits 8-11 are bits 0-3 of port `$DD`. The ports have 0 where a button is
pressed, and most games turn that around for their own copy. So both pads together can enter any byte in one frame.

Pause causes a non-maskable interrupt (NMI) at the end of the frame's picture: the CPU calls `$0066`, even with interrupts
off. To cause another one, let go of the button for a frame first.

On the Game Gear:

| Bit | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 |
|---|---|---|---|---|---|---|---|---|
| Button | Up | Down | Left | Right | 1 | 2 | Start | Power |

Start is an ordinary button there, in bit 7 of port `$00`. Bits 6 and 7 of port `$DC` are the second pad's, which is never there.

Say what is happening with subtitles, which BizHawk also shows. They don't affect
grading. The [video](../rendering.md) shows any message, and gives these two a
special meaning:

```python
from acekit.bk2 import ACE_START, PAYLOAD_ENTRY
write_movie(..., subtitles=[(first_frame, frames, ACE_START), (first_frame, frames, PAYLOAD_ENTRY)])
```

`ACE_START` is where a viewer first sees the game do something weird, not where the setup
begins. `PAYLOAD_ENTRY` is where the payload itself goes in.

Movies made another way must use the `Genplus-gx` core with the settings above, start
from power-on, and have the SHA-1 of the ROM (`SHA1`) in the header. BizHawk uses another core for these
consoles unless told otherwise, and its defaults differ. Set the region, turn the FM sound chip off except for
`SMS_JP`, and on the Game Gear set the right port to nothing.

## Tools

```sh
acekit grade /task ~/submission                        # same tests as the real grader
acekit make-movie /task ~/submission my.bin out.bk2    # use your own payload
```

The real grader uses the same emulator library.

```python
from acekit.sms import MasterSystem

with MasterSystem(open("/task/game.sms", "rb").read(), "SMS_US") as sms:    # or another console, such as "GG_US"
    sms.watch_exec(0x0066)        # record when this address executes
    sms.watch_write(0xC120)       # record what the CPU writes to this address
    sms.frame(0, 400)             # run 400 frames with nothing held
    state = sms.save_state()
    sms.frame(0x010)              # hold button 1 for one frame
    print(sms.hits())             # frame, address and registers of each hit
    print(sms.registers(), sms.read(0xC000, 16).hex())
    open("screen.png", "wb").write(sms.screenshot())
    sms.load_state(state)
```

`af2`, `bc2`, `de2` and `hl2` are the other set of registers. Watches and `MasterSystem(rom, console, trace=True)`,
which `trace()` needs, slow emulation. Hits and traces name work RAM as `$C000`-`$DFFF`, whichever copy the game used.
`read` sees memory as the CPU does, with the cartridge as it is switched in at the moment.

`sjasmplus --raw=out.bin code.asm` assembles code. `r2 -a z80` disassembles it.

## For task authors

- Take `SMS_EU` for a game that was only sold in Europe. Many of those run too fast or show errors at 60 Hz.
- Use a plain dump, without an extra 512 bytes at the start, which BizHawk removes before it hashes the game.
- Games for the light gun, the paddle or the sports pad can't be tasks: the core connects that instead of the normal pad,
  and the emulator refuses to start. It knows them by their checksum.
- Some Game Gear cartridges have a Master System game. The core knows most of them, and shows their whole picture. Start is
  then Pause.
- The emulator is built from BizHawk's source with a small patch that reports what the Z80 does: see
  `nix/gpgx.nix`. `sms-regions` in `nix/checks.nix` compares it with BizHawk's own.
