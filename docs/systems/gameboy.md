# Game Boy

## Reference machine

| Setting | Value |
|---|---|
| Emulator | SameBoy core, version pinned by `flake.lock` |
| Model | Set per task: `dmg` (DMG-B) or `cgb` (CGB-E) |
| Boot ROM | SameBoy's open-source replacement, not Nintendo's |
| Power-on RAM | Pseudo-random, fixed by the task's `seed` |
| Save data | None |
| Controller | One standard pad. Opposite directions together are allowed |
| Input rate | One button mask per emulated frame |

Every replay starts from power-on. Savestates and memory writes are available for
research, but a graded replay cannot use them.

A second emulator, Gambatte, replays each solve. Its verdict is advisory because
the two emulators can differ in timing: a mismatch means a person should look.

## Submission

A submission is one JSON file:

```json
{
  "recording": [[0, 400], [128, 1]],
  "payload_addr": 53248,
  "encoder": [{"constant": 0, "bits": [1, 2, 4, 8, 16, 32, 64, 128]}],
  "suffix": []
}
```

- `recording`: `[button mask, frame count]` pairs that trigger the exploit and
  leave your bootstrapper waiting for input.
- `payload_addr`: where your bootstrapper puts the payload and then jumps.
- `encoder`: the frames sent for each payload byte. A frame's buttons are
  `constant`, XORed with `bits[i]` for every bit `i` set in the byte. Bit 0 is
  the lowest bit. `constant` and `bits` both default to zero.
- `suffix`: optional frames sent after the payload.

| Bit | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 |
|---|---|---|---|---|---|---|---|---|
| Button | Right | Left | Up | Down | A | B | Select | Start |

## Payload

The grader sends `payload_size` bytes of SM83 machine code that you will not have
seen. It disables interrupts, writes 16 bytes at `result_addr`, then loops
forever. It has to:

1. be in memory, complete and unmodified, when the CPU first executes
   `payload_addr`;
2. be loaded entirely in `$8000`-`$FFFF`, without overlapping the result area.

The grader runs several payloads, and all of them must work.

## Tools

```sh
acekit grade /path/to/task submission.json   # the real grader, with fresh payloads
```

```python
from acekit.sameboy import GameBoy

with GameBoy(open("game.gb", "rb").read()) as gb:
    gb.frame(0, 400)              # run 400 frames with nothing held
    state = gb.save_state()
    gb.frame(0x80)                # hold Start for one frame
    gb.run_until(0x0150)          # execution breakpoint
    print(gb.registers(), gb.read(0xC000, 16).hex(), gb.trace(20))
    open("screen.png", "wb").write(gb.screenshot())
    gb.load_state(state)
```

`rgbasm`, `rgblink` and `rgbfix` assemble code. `r2 -a gb` disassembles it.
