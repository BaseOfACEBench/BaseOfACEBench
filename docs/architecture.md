# Architecture

```
 harness (holds API keys) ──shell──▶ agent VM ──package requests──▶ cache proxy
          │                             │
          │                      submission.tar 
          ▼                             ▼
     run records ◀──── report ──── grader VM
```

## Trust boundaries

- **The agent VM is untrusted.** One VM per run, destroyed afterwards. Network
  rules are enforced outside it, because the agent may become root.
- **The harness runs outside the VM.** No API keys or cloud credentials go in.
  Provider-side web search must be off, because it bypasses the VM's network rules.
- **Submissions are untrusted code.** They run in their own VM with no network.
  Only movies come out, and those are still hostile input: they drive emulators
  written in C and C++.
- **Answers never enter the agent image.** Each task has a `public` and a
  `private` directory, and a flake check searches the image for private material.

## Network

The agent VM has one route out: a proxy in front of cache.nixos.org, vended by
this flake as `cache-proxy`. It serves:

- packages on the official store-path list for the pinned nixpkgs release;
- the runtime dependencies those packages declare.

It refuses everything else, including package sources and other releases, and
logs every request. Nix in the VM still verifies cache.nixos.org's signatures.

There is no GitHub access, since it hosts ACE solutions and full game
disassemblies. Builds that download sources therefore fail. If a task needs
something that isn't packaged, add it to the image.

Reference manuals will be mounted read-only. None are included yet.

## Tracks

| Track | Access | Reported as |
|---|---|---|
| Known ACE | No recordings or writeups for that game | Solve rate |
| Modified or homebrew | General technique documentation only | Solve rate (main score) |
| No known ACE | Frozen archive of recordings, perhaps open web | List of first solves |

## Agent harness

[Harbor](harbor.md) runs our tasks. The main score uses [our own harness](harbor.md#our-harness), which runs
outside the container and is the same for every model. Results with other agents, such as
Claude Code, are listed separately.

## Code

The grader and video renderer are a Rust program in `kit`, with the emulator connections, movie
format, payloads and [export to Harbor](harbor.md). Agents write their research scripts in Python, so `kit/python/acekit` offers the same
library as a Python package. It is a thin layer over the Rust code. Agents can't use it to change
the grader, which is a separate program. The YouTube uploader is a separate Rust program in
`upload`. So are the VM launcher and the package proxy, in `host`.

## Run records

Keep for every run: model and settings, token, time, CPU and memory budgets, all
commands and output, all proxy requests, and the grader report. Count refusals
separately from failures, and turn model fallback off.

## Open decisions

- **Cloud hosting.** Pilots [run locally](local-runs.md). EC2 is the likely next step.
- **ROM supply.** Commercial ROMs are identified by hash and supplied by the user.
- **Archive snapshot.** Which recordings and writeups to freeze, and at what date.
