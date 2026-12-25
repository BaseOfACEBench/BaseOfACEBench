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
- Nearly everything prebuilt in nixpkgs, for your research. That includes Ghidra, and PyGhidra to
  use it from Python:

  ```sh
  nix shell nixpkgs#lua -c lua -v
  export GHIDRA_INSTALL_DIR=$(nix build --no-link --print-out-paths nixpkgs#ghidra)/lib/ghidra
  nix shell --impure --expr 'with import <nixpkgs> {}; python3.withPackages (p: [ p.pyghidra ])' -c python3 script.py
  ```

You are the user `agent` in a disposable container. Apart from those packages it has no
network access, so building something that downloads its source fails.

## What to deliver

Put `solve` and `manifest.json` in `/home/agent/submission/`, as the console's document
describes. They are collected when you finish. `solve` runs in a new container with only the
installed tools, so nothing you got from nixpkgs is there.

To test them the way the grader does, run:

```sh
acekit grade /task /home/agent/submission
```

Keep your notes, scripts and movies in `/home/agent/research`. That folder is saved too, but
not graded. Leave copies of the game out of it.

You are graded with new random payloads that you will not see. All of them must work.
Nothing else counts, and there is no partial credit.

## Rules

- Start from power-on with blank save data, and use only the inputs that the console's
  document allows.
- The bug must be in the game. Don't exploit the emulator, the grader or this container.
- Savestates and writing to memory are fine for research, but not in what you deliver.

## Two stages

1. **Solve (this stage, @HOURS@ hours):** get any solve that passes, as fast as you can. The stage
   ends when you say that you are done and your submission passes. If time runs out first, there is no second stage.
2. **Refine (@REFINE_HOURS@ hours, however long this stage takes):** make the payload run as early in the
   game as possible.

Both results count, and the first can't get worse later. So solve first, and take notes on
what could be faster.

## Exploring

- Before you commit to a route, survey the game's main systems for different kinds of bugs.
- Keep at least two independent approaches open until real inputs give you control of the
  program counter. Two ways to use the same bug count as one approach.
- When a route stalls, compare it with the others again before you put more time into it.

Nobody will answer questions. Choose your own approach, and keep going
until `acekit grade` reports `"solved": true` or your time runs out.
