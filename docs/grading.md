# Grading

A submission is a program, `solve`, that turns any payload into a BizHawk movie
(`.bk2`) that makes the game run that payload. Each console's page has the exact
interface.

```sh
nix run .#grader -- grade <task directory> <submission directory or .tar> --save results/
```

The grader:

1. loads the submission, then generates 3 random payloads;
2. runs `solve` on each in a fresh VM with no network;
3. checks that each movie matches the task's machine and starts from power-on;
4. replays each movie with BizHawk's emulator library, checking that the CPU
   executed the payload while all of it was in memory, unmodified, and that the
   payload's 16-byte result is correct.

All of it must pass. `--save` keeps the payloads, movies and report, so a person
can open a movie in BizHawk or [render a video](rendering.md).

## Why it works this way

- **Payloads are hidden** until the submission is final, so results cannot be
  precomputed.
- **The execution check stops faked results.** `solve` sees the payload and could
  compute its result, then write it with an ordinary memory bug. But it can't pass
  without the CPU really running the payload's bytes.
- **Running code from RAM is not proof by itself.** Many games do it normally.
- **Movies that start from a savestate or save RAM are rejected,** since those
  could contain the exploit.

For Game Boy, a replay on Gambatte, a separate emulator, is reported as
`second_emulator_agrees`. It is advisory because emulators differ in timing. A
mismatch means a person should look.

## Long movies

Until the test movies first differ, the game can't know which payload it will
get, so that part is replayed only once. The emulator process is then copied, and
each copy plays the rest of one movie. Only this last part is followed
instruction by instruction, which is slow.

Tasks with long movies can raise `solve_timeout`, in seconds, in `task.json`.

## Why not the BizHawk application

BizHawk defines the movie format and the exact emulator builds, so any passing
movie should also play in BizHawk itself. Grading uses those emulator builds
directly, without the desktop application, which is slower and stalls when it has
no real screen. `nix flake check` compares the two on short movies, for each
console. That can miss a difference that only shows up in one game, so play a
notable solve in BizHawk by hand before publishing it.

## Known gaps

- Game Boy Advance and Genesis have no second emulator to compare with.
- Partial credit (memory corruption, program counter control) is not automated.
- Exploits that cannot load a full payload need manual review.
- BizHawk always uses the same power-on RAM. A solve may depend on it.
- Emulators run on the host, inside the grader process, on movies made by
  untrusted code. Move this into a VM before grading at scale.
- Games with a real-time clock have not been checked for determinism.
