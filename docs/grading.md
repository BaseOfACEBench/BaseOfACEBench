# Grading

A submission is a fixed input recording plus a table that maps payload bytes to
button presses. The recording must leave a bootstrapper running that reads a
payload from the controller and jumps to it.

For each of 3 fresh random payloads, the grader:

1. boots the reference emulator from power-on;
2. plays the recording, then the encoded payload;
3. checks that the CPU executed the payload's first byte while the whole payload
   was in memory, unmodified;
4. checks that the payload's 16-byte result is correct.

A task is solved only if every payload passes.

## Why it works this way

- **Payloads are hidden** until the submission is final, so results cannot be
  precomputed.
- **The encoder is a table, not code.** Code could simulate the payload and fake
  its result with an ordinary memory write.
- **Running code from RAM is not proof by itself.** Many games do it normally.

## Known gaps

- Partial credit (memory corruption, program counter control) is not automated.
- Exploits that cannot fit a bootstrapper need manual review.
- The replay uses one power-on RAM pattern. A solve may depend on it.
- The first emulator runs inside the grader process, so a crash there ends
  grading without a report.
- Games with a real-time clock have not been checked for determinism.
