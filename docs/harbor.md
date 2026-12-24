# Running in Harbor

[Harbor](https://harborframework.com/docs) runs agents on tasks in containers. It can
run many agents and trials, and keeps their logs. We use it only for that: the task
format and the grader are ours, and `solve` is graded by the same code as with
`nix run .#grader`.

```sh
nix run .#harbor-export -- <task directory> <new Harbor task directory>
HARBOR_TELEMETRY=off harbor run -p <Harbor task directory> -a <agent> -m <model> -e podman -o jobs
```

The task directory is a complete one, made by [`prepare`](runs.md) or a homebrew task
such as `nix build .#task-gameboy-overrun`. Add `--engine docker` if you use Docker.
Harbor needs `docker-compose`, also with Podman. It was tested with Harbor 0.31.0.

**The Harbor task contains the ROM and BIOS.** Don't publish it to a registry. Don't run
it with a cloud sandbox either, which uploads it there. Homebrew tasks are the exception.

The first export of a console loads images of about 4 GB, which takes minutes.

## What runs where

| Container | Has | Network |
|---|---|---|
| Agent | The game, the console's document and the same tools as the agent VM | None by default |
| Grader | The submission, hidden payloads and the reward | None |
| Solver | `solve`, which is untrusted, and one payload at a time from the grader | None |

The solver gets its work through a socket. It has no privileges and can't see the
grader's files. The grader gives a reward of 1 or 0, and none if it could not reach a verdict.
`report.json`, the movies and the payloads are in the trial's `verifier/` folder.

To test the setup without a model, export with `--solution <submission>` and run
Harbor's agent `oracle`. It hands in that submission. Never test a model on a task
exported this way.

## The prompt

`harbor/instruction.md` is what the agent reads. It gives the goal, environment, rules
and grading, and no advice on how to find bugs or organize the work, like most
benchmarks. Such advice helps some models and hurts others, so runs with it must be
reported separately. The [Claude Code prompt](claude-code-prompt.md) has a lot of it, and
is for informal runs.

## Known gaps

- **No model has run this way yet.** Agents that Harbor installs in the container, such
  as Claude Code, need a network route to their provider, and may not start in an image
  without the usual system folders. An agent that runs outside the container needs neither.
- **No package proxy.** Agents only have the installed tools, unlike in the
  [VM](local-runs.md).
- **Containers isolate less than VMs.** They share this computer's kernel.
- Emulators run in the grader's container, on movies made by untrusted code. A movie that
  took over an emulator could write the reward. `nix run .#grader` has the same gap, on the host.
