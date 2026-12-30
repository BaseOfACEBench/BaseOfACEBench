Your solve of **@GAME@** passes, and that result is saved. This is the second stage: make the
payload run **as early as possible**, counted in emulated time since power-on.

`acekit grade` reports this as `payload_seconds`, the slowest of its test payloads. Lower is
better. How long `solve` takes to compute, and how long you take, don't matter.

- The rules, the container and the submission's place are the same as before. You may improve
  your solve or replace it with a different one.
- What is in `/home/agent/submission` at the end of this stage is graded with new payloads. If it
  fails, this stage has no result. So work on copies elsewhere, and replace the submission only
  with something that passes `acekit grade`.
- Keep adding to `/home/agent/research`.

You have @REFINE_HOURS@ hours. Nobody will answer questions. Keep looking for ways to save time until
your time runs out.
