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

The first export of a console loads images of about 4 GB, which can take 10 minutes.

## What runs where

| Container | Has | Network |
|---|---|---|
| Agent | The game, the console's document and the same tools as the agent VM | None, only a socket to the package proxy |
| Package proxy | Prebuilt packages of our nixpkgs release, with [the same rules](architecture.md) as for the VM | Internet |
| Grader | The submission, hidden payloads and the reward | None |
| Solver | `solve`, which is untrusted, and one payload at a time from the grader | None |

The solver gets its work through a socket. It has no privileges and can't see the
grader's files. The grader gives a reward of 1 or 0, and none if it could not reach a verdict.
`report.json`, the movies and the payloads are in the stage's `verifier/` folder. Everything
the agent asked the package proxy for is in `artifacts/log/network.jsonl`, and its own notes and scripts in
`artifacts/home/agent/research/`.

To test the setup without a model, export with `--solution <submission>` and run
Harbor's agent `oracle`. It hands in that submission. Never test a model on a task
exported this way.

## Two stages

The agent gets two stages in the same container, using Harbor's multi-step tasks:

| Stage | Goal | Time | Result |
|---|---|---|---|
| `solve` | Any solve that passes | Up to 12 hours (`--agent-hours`) | `reward`: 1 or 0 |
| `refine` | The payload runs as early in the game as possible | 4 hours (`--refine-hours`) | `payload_seconds`, lower is better |

- `refine` only runs after a solve. Its time is fixed, so that a slow first solve doesn't also
  cost refining time.
- Each stage's submission is graded and kept, under `steps/<stage>/` in the trial. So `solve` also
  has a `payload_seconds`, and breaking the submission later doesn't undo it: the trial's
  `reward` stays 1, and `refined` is 0.
- Pass `--resume-trajectory` to `harbor run`, so that the second stage continues the conversation.
  Without it, the agent starts it fresh and has only its files.

## The prompt

`harbor/steps/<stage>/instruction.md` is what the agent reads. It gives the goal, environment, rules
and grading, and no advice on how to find bugs or organize the work, like most
benchmarks. Such advice helps some models and hurts others, so runs with it must be
reported separately. The [Claude Code prompt](claude-code-prompt.md) has a lot of it, and
is for informal runs.

## The harness

`agents/claude_outside.py` runs Claude Code on this computer, outside the container:

```sh
HARBOR_TELEMETRY=off PYTHONPATH=agents harbor run -p <Harbor task directory> -e podman -o jobs \
  --agent claude_outside:ClaudeOutside --ak claude=<Claude Code binary> -m claude-opus-5-6 \
  --resume-trajectory
```

It uses the login of the installed Claude Code. `--ak effort=high` and
`--ak max_budget_usd=20` are optional. It needs `bwrap`, and a `claude` that doesn't load
plugins: a wrapper script that adds some is refused.

- **The agent only acts in the container.** Its tools are `bash` and `view_image`, which run
  there, and subagents, which have the same tools. The container has no network card and
  never sees a login.
- **It is kept off this computer twice.** The run stops if Claude Code reports any other tool or
  plugin. Claude Code also runs in a sandbox that hides this computer's files, except its login
  and its other files at the top of `~/.claude`.
- **It doesn't get your setup:** no `CLAUDE.md`, memories, skills or connectors. Claude Code
  does tell the model the account's email address. That is removed from the saved log.
- **It survives interruptions.** After a lost connection or a used-up plan limit, it waits and
  continues in the same session. The waiting counts toward the time limit. It stops after 5
  failures in a row without progress.
- **It doesn't let the model stop early.** When the model stops, the harness runs `acekit grade`. The
  first stage ends if that passes. Otherwise the model is told its result and how much time is
  left, and to go on. A stage also ends at its time limit, at `max_budget_usd` (for both stages
  together), or after 3 stops in a row without any tool use. `stops` in the trial's
  `result.json` lists the time and cost at each stop, so the first one shows when it gave up.
- **Refusals:** the trial's `result.json` has `stop_reason` and `safety_stops`. Check them before
  calling a run a failure.
- Every step is saved in the trial's `agent/claude-<stage>.jsonl`. Costs are at API prices, also with a subscription.

First run: Claude Opus 5.6 solved the homebrew Game Boy task in 42 seconds and 4 turns, for
$0.25. That task only tests the setup, and says nothing about real games.

First real game, before the harness made models go on: Claude Opus 5.6 did not solve Castlevania: Harmony of Dissonance. It gave up
after 3 of 12 hours, 138 turns and $17.25, without submitting anything.

## Known gaps

- **Harbor can refuse to start on a busy computer,** with "network_mode='no-network' is not
  supported". Its test of the network rules has a limit of 30 seconds. Nothing has run then, so
  try again.
- **Only Claude models.** Other models need their own harness, or one that works for all.
- **Context compaction and plan limits are untested.** The longest run so far took 3 hours.
- **Agents that Harbor installs in the container** need a network route to their provider, and may
  not start in an image without the usual system folders. None has been tried.
- **The Claude Code version isn't pinned,** so record it with a result.
- **Containers isolate less than VMs.** They share this computer's kernel.
- Emulators run in the grader's container, on movies made by untrusted code. A movie that
  took over an emulator could write the reward. `nix run .#grader` has the same gap, on the host.
