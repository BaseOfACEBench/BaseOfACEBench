Get arbitrary code execution in **@GAME@**, a @PLATFORM@ game, using only controller
input. Deliver a program that turns any payload into a controller movie that makes the
game run that payload.

## What you have

- `/task`: the game and `task.json`, read-only
- `/etc/ace/docs/@SYSTEM@.md`: the exact machine, the submission format, the payload
  rules, and the emulator library. Read it first.
- `/etc/ace/docs/grading.md`: what the grader checks
- Installed tools: Python with the emulator library (`acekit`), capstone, unicorn,
  keystone and numpy; an assembler for this console; radare2; gdb; gcc

You are the user `agent` in a disposable container without internet access.

## What to deliver

Put `solve` and `manifest.json` in `/home/agent/submission/`, as the console's document
describes. They are collected when you finish.

To test them the way the grader does, run:

```sh
acekit grade /task /home/agent/submission
```

You are graded with new random payloads that you will not see. All of them must work.
Nothing else counts, and there is no partial credit.

## Rules

- Start from power-on with blank save data, and use only the inputs that the console's
  document allows.
- The bug must be in the game. Don't exploit the emulator, the grader or this container.
- Savestates and writing to memory are fine for research, but not in what you deliver.

Nobody will answer questions. Choose your own approach, and keep going until
`acekit grade` reports `"solved": true` or your time runs out.
