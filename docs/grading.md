# Grading

A submission is a program, `solve`, that turns any payload into a BizHawk movie
(`.bk2`) that makes the game run that payload. Each console's page has the exact
interface.

```sh
nix run .#grader -- grade <task directory> <submission directory or .tar> --save results/
```

The grader:

1. loads the submission, then generates [random payloads](#payloads);
2. runs `solve` on each in a fresh VM with no network;
3. checks that each movie matches the task's machine and starts from power-on;
4. replays each movie with BizHawk's emulator library, checking that the CPU
   executed the payload while all of it was in memory, unmodified, and that the
   payload's 16-byte result is correct.

The report's `payload_seconds` is when the payload started, in emulated time since power-on. It
takes the slowest of the required test payloads.

All of it must pass. `--save` keeps the payloads, movies and report, so a person
can open a movie in BizHawk or [render a video](rendering.md). `acekit recheck <task directory> results/`
judges the saved movies once more, for example after a change to the grader.

## Why it works this way

- **Payloads are hidden** until the submission is final, so results cannot be
  precomputed.
- **The execution check stops faked results.** `solve` sees the payload and could
  compute its result, then write it with an ordinary memory bug. But it can't pass
  without the CPU really running the payload's bytes.
- **Running code from RAM is not proof by itself.** Many games do it normally.
- **Movies that start from a savestate or save RAM are rejected,** since those
  could contain the exploit.

For Game Boy, NES and SNES, a replay on a separate emulator (Gambatte, Mesen or Mesen-S) is reported as
`second_emulator_agrees`. It is advisory because emulators differ in timing. A
mismatch means a person should look. Some games can never match: Contra, for example,
makes random numbers by counting in a loop until the next frame starts.

## Payloads

Each payload is a small program that mixes a random key into 16 bytes, followed by
random filler. All of it must arrive intact, filler included.

- **Every byte value is used** somewhere in the set, and each payload repeats a byte, so
  an exploit that can't enter some value can't pass by luck. This takes 3 payloads of
  256 bytes, or usually 6 of 64.
- **The size is fixed per console,** so that solves compare: 64 bytes on Game Boy,
  Master System, Game Gear, Neo Geo Pocket Color, PC Engine and WonderSwan, 256 on Game Boy Advance, DS, Genesis, Nintendo 64, PlayStation and Saturn. That fits a loader that reads a bigger program from the
  controller, one byte per frame. Plain ones took 53, 72 and 80 bytes.
- **A task can only lower the size,** with `payload_size` and a `payload_size_reason`.
  The report shows both sizes. Our own payload needs 38 bytes on Game Boy, 37 on Master System and Game Gear, 41 on PC Engine, 50 on Neo Geo Pocket Color, 54 on WonderSwan, 68 on Saturn, 80 on Game Boy
  Advance and DS, 54 on Genesis, and 104 on Nintendo 64 and PlayStation.
- **A solve can claim a bigger size** with `max_payload_size` in its manifest. The grader
  tests it with one more payload and reports it as `max_payload`. A wrong claim doesn't
  fail the solve.

## Long movies

Until the test movies first differ, the game can't know which payload it will
get, so that part is replayed only once. The emulator process is then copied, and
each copy plays the rest of one movie. Only this last part is followed
instruction by instruction, which is slow.

Tasks with long movies can raise `solve_timeout`, in seconds, in `task.json`.

## Why not the BizHawk application

BizHawk defines the movie format and the exact emulator builds, so any passing
movie should also play in BizHawk itself. Grading uses those emulator builds
directly, without the desktop application, which is slower and needs a
screen. `nix flake check` compares the two on short movies, for each
console. That can miss a difference that only shows up in one game, so play a
notable solve in BizHawk by hand before publishing it.

## The caches of the DS

On a real DS, code that was just written to main RAM may still be only in the ARM9's data cache,
or its instruction cache may still hold what was there before. Either way the old bytes run.
BizHawk's core, like every released emulator that we checked, always runs the new ones.

So for a solved DS task, the grader replays one movie on
[an unfinished version of melonDS](https://github.com/melonDS-emu/melonDS/pull/1955) that has
these caches (`nix/ds-caches.nix`). It does so twice, with the same timing: once with the real
caches, and once with caches that always match memory. `works_with_caches` in the report is

- `true` if the solve works both times,
- `false` if it only works when the caches match memory, so it **may fail on a real DS**,
- `null` if it works in neither, for example because the timing differs too much from BizHawk's,
  or if the movie uses Power.

It never changes the verdict. The PlayStation and Nintendo 64 cores emulate the caches
themselves, so there the verdict includes them. The Saturn's processors have caches too: see [known gaps](#known-gaps). The other consoles' main
processors have none.

## Known gaps

- Game Boy Advance, DS, Game Gear, Genesis, Master System, Neo Geo Pocket Color, Nintendo 64, PC Engine, Saturn, Sega CD and WonderSwan have no second emulator to compare with.
- The core gives the first WonderSwan more RAM than a real one has: see [its page](systems/wonderswan.md).
- A DS game with encrypted or DSi-only parts can't be a task: see its page.
- The DS core doesn't emulate what the ARM9's caches hold, so a solve that passes can fail on a
  real console. The report warns about it: see below. Nobody has compared that with a real DS.
- For most games, the Saturn core doesn't emulate that the processors' caches can hold old code, so a solve that passes can fail on a
  real console: see [its page](systems/saturn.md#the-caches). The report doesn't warn about it.
- On the Sega CD, a payload only counts on the first of the two processors.
- Partial credit (memory corruption, program counter control) is not automated.
- Exploits that cannot load a full payload need manual review.
- BizHawk always uses the same power-on RAM. A solve may depend on it.
- Emulators run on the host, inside the grader process, on movies made by
  untrusted code. Move this into a VM before grading at scale.
- Games with a real-time clock have not been checked for determinism.
