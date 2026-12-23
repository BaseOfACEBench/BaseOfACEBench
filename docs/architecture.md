# Architecture

```
 harness (holds API keys) ──shell──▶ agent VM ──package requests──▶ cache proxy
          │                             │
          │                      submission.json
          ▼                             ▼
     run records ◀──── report ──── grader VM
```

## Trust boundaries

- **The agent VM is untrusted.** One VM per run, destroyed afterwards. Network
  rules are enforced outside it, because the agent may become root.
- **The harness runs outside the VM.** No API keys or cloud credentials go in.
  Provider-side web search must be off, because it bypasses the VM's network rules.
- **The grader runs elsewhere.** Only the submission file crosses over. It is
  still hostile input: it drives emulators written in C and C++.
- **Answers never enter the agent image.** Each task has a `public` and a
  `private` directory, and a flake check searches the image for private material.

## Network

Default: only a proxy to the binary cache, for the pinned nixpkgs revision.
There is no live GitHub access, since it hosts ACE solutions and full game
disassemblies. Reference manuals are mounted read-only.

## Tracks

| Track | Access | Reported as |
|---|---|---|
| Known ACE | No recordings or writeups for that game | Solve rate |
| Modified or homebrew | General technique documentation only | Solve rate (main score) |
| No known ACE | Frozen archive of recordings, perhaps open web | List of first solves |

## Run records

Keep for every run: model and settings, token, time, CPU and memory budgets, all
commands and output, all proxy requests, and the grader report. Count refusals
separately from failures, and turn model fallback off.

## Open decisions

- **Hosting.** This decides what the CDK output deploys.
- **ROM supply.** Commercial ROMs are identified by hash and supplied by the user.
- **Archive snapshot.** Which recordings and writeups to freeze, and at what date.
- **Name.**
