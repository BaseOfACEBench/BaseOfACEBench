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
   payload's 16-byte result is correct;
5. plays one movie in the real BizHawk application and checks the result again.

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

A replay on Gambatte, a separate emulator, is reported as
`second_emulator_agrees`. It is advisory because emulators differ in timing. A
mismatch means a person should look.

## Known gaps

- Partial credit (memory corruption, program counter control) is not automated.
- Exploits that cannot load a full payload need manual review.
- BizHawk always uses the same power-on RAM. A solve may depend on it.
- Emulators run on the host, inside the grader process, on movies made by
  untrusted code. Move this into a VM before grading at scale.
- Games with a real-time clock have not been checked for determinism.
