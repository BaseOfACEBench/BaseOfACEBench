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

`harbor/template/steps/<stage>/instruction.md` is what the agent reads. It gives the goal, environment, rules
and grading. Its only advice on method is a few lines in the `solve` stage: survey first, and keep
independent approaches open. They were added after two Castlevania runs spent most of their
time on one bug. Whether they help is not measured yet.

Keep further advice out: it helps some models and hurts others. Runs with different prompts
aren't comparable, so report them separately. The [Claude Code prompt](claude-code-prompt.md)
has a lot more advice, and is for informal runs.

## Our harness

`ace-harness` is our own agent loop, the same for every model. Use it for the main score. It is a
Rust program in `harness/`, and runs on this computer, outside the container. `harbor/agents/ace_harness.py`
only connects it to Harbor.

```sh
export OPENROUTER_API_KEY=...
HARBOR_TELEMETRY=off PYTHONPATH=harbor/agents harbor run -p <Harbor task directory> -e podman -o jobs \
  --agent ace_harness:AceHarness --ak harness=$(nix build --print-out-paths .#harness)/bin/ace-harness \
  -m openrouter/<model> --ak upstream=<provider> --ak effort=high --ak budget_usd=20 --resume-trajectory
```

| Provider | Model | Login | Also needs |
|---|---|---|---|
| OpenRouter | `openrouter/<its name>` | `OPENROUTER_API_KEY` | `upstream`: the one company that may serve the model, by OpenRouter's short name. Otherwise it could change during a run |
| Amazon Bedrock | `bedrock/<model or inference profile ID>` | The usual AWS login, or `AWS_BEARER_TOKEN_BEDROCK` | `context`: the size of the model's context in tokens. `region`, unless your AWS settings have one. `prices`, if they can't be looked up: `<input>,<cache read>,<cache write>,<output>` in dollars per million tokens |

- **Which host:** for a score, use the maker's own hosting, also if it trains on what we send. If there is none, use
  the host with the highest precision that it states, such as `fp8` over `fp4`. Don't use a host that states none,
  unless it is the maker or a big cloud. `hosts` in the report's settings has the host and its precision, so give both
  with a result. OpenRouter blocks hosts that train on data unless your privacy settings there allow them.
  Before using real games, consider that solutions sent to such a host could end up in later models.
- **Bedrock's prices** come from AWS's price list, which needs the permissions `pricing:GetProducts` and
  `bedrock:GetFoundationModel`. It has no clear entry for some models. Then a run with a budget needs `prices`, and one
  without has no costs. The settings in the report have the prices that were used.
- **Tools:** `bash` and `view_image` act in the container. `wait` and `stop` are for background jobs.
  `submit` says that the submission is ready.
  `spawn_agent`, `send_message` and `status` are for subagents. Calls made together run at the same time. Models
  that can't see images don't get `view_image`. If that only turns out during the run, it is taken away then
  (`images_rejected`). An argument that a tool doesn't have is an error, so that nothing is silently ignored.
- **Submitting:** `submit` runs `acekit grade` on a copy of the submission, as a job like any other, and the agent
  gets the report. In the first stage, a pass ends the stage, with that copy as the result. If the submission was
  changed meanwhile, the change is kept in `~/research`. Harbor's own grading afterwards is what counts, also
  for an agent that never submitted. `submits` in the trial's `result.json` lists them.
- **Command output** has the errors where they happened. Over 30,000 bytes, the model gets the start and end, and
  the name of a file with all of it.
- **Slow commands:** when the model's time for a command is up (2 minutes, unless it asks for up to an hour), the
  command isn't stopped. It becomes a background job, for up to an hour more. The model gets the job's number, the
  end of the output so far, and the name of the file that has the rest.
- **Background jobs:** `bash` can run a command in the background. Its output comes as mail when it ends, when
  everything it started has ended too, unless that left the process group with `setsid`. What a command in the foreground starts like that isn't a job.
- **Subagents** have the same model and container, and their own conversation. At most 4 run at the same time
  (`subagents`, 0 for none). They get the task's text and the main agent's instructions, and can't start agents
  themselves. One that is done keeps its conversation, and a message continues it, also in the next stage.
- **Folders:** a subagent's commands start in `~/research/<name>`. All agents can read each other's files.
  Subagents are told to change only their own, and not `~/submission`, but nothing enforces that.
- **Costs:** the main agent sees what each subagent spent, and the run's budget if there is one. It can give a
  subagent a limit. At the limit, the subagent gets one more request to write down what it found, so it ends a
  little over. The main agent can then give it more.
- **Mail** has job outputs, messages and what subagents write at their end. An agent gets it before
  its next request to the model. It also ends any waiting for commands: after 1 second, those that still
  run go to the background. So no command or subagent can block an agent that has mail. A
  message sent with `interrupt: false` is the exception: it waits until the commands are done. Only
  a request to the model isn't interrupted.
- **Stopping** a job ends its processes in the container. A stopped subagent ends its jobs too, but
  a request to the model that it is waiting for is finished and paid. When a stage ends, everything is stopped.
- **Reasoning** goes back to the model exactly as the provider sent it.
- **Long conversations** are shortened the same way for every model. At 200,000 tokens (`compact_at`), or
  less if the model's context is small, the model writes notes. They replace the conversation, and only the
  task's text stays. This counts new outputs that the model hasn't seen yet, by an estimate. If there is no room
  to write notes about them, they are cut first.
- **Effort** is the provider's default unless you set it. The levels of different models aren't
  comparable, so report it with the score.
- **Errors** are tried again, with waits of up to 10 minutes, or longer if the provider asks for it. If it is
  down, busy or out of reach for 2 hours (`outage_seconds`), the run ends with an error, which is not a failed
  attempt by the model. So do 8 other errors in a row, such as broken answers or an expired AWS login. The
  time limit goes on during the waits. `waited_seconds` has their total for the main agent, and for each subagent.
- **Refusals:** a refused request is sent once more, unchanged. If the main agent is refused again, the run ends
  with `"ended": "refused"`. Nothing is passed to another model. `refusals` lists all of them, also those that the
  second try got past (`recovered`), so mention them with a score. A refused subagent doesn't end the run. The main
  agent is told that it may be a false positive, and to start a new subagent with a plain, accurate description of
  the work, because a message would continue the conversation that was refused.
  A request that OpenRouter's moderation or a guardrail blocked counts as one too.
- **Early stops:** ending a turn doesn't submit anything. If nothing is running, the model is told how much time is
  left, to go on, and that nobody will answer questions. After 3 of these in a row without any tool use, the stage ends. `stops` lists them.
- **Time and budget** work as described for Claude Code below. The budget is for all agents
  together, and checked before each request, so the last ones can go a little over. Requests that subagents
  are waiting for when the stage ends are missing in the cost. A main agent that ends its turn while jobs or
  subagents run hasn't stopped: it gets the next mail, or after 10 minutes without any, a list of what runs.
- `extra` adds anything to each request, for settings that only one model has.
- The trial's `result.json` has the settings, cost, stops, retries and the models that answered. Every step
  is in the trial's `agent/ace-<stage>.jsonl`, with the `agent` that made it.

To work on it: `nix develop .#harness`, then `cargo test` in `harness/`. The tests use a pretend provider.
The program doesn't depend on Harbor. It talks to whoever starts it in lines of JSON, as described in
`harness/src/main.rs`.

## Claude Code

Results with it are a separate category, because it only runs Claude models and has its own
prompts and subagents.

`harbor/agents/claude_outside.py` runs Claude Code on this computer, outside the container:

```sh
HARBOR_TELEMETRY=off PYTHONPATH=harbor/agents harbor run -p <Harbor task directory> -e podman -o jobs \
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
- **Our harness hasn't run with a real model yet,** only with pretend providers.
- **How Bedrock reports a refusal by Claude isn't documented.** We count the stop reasons
  `content_filtered` and `guardrail_intervened`. Check the log of a run that ended oddly.
- **Bedrock costs ignore higher prices for long prompts,** which some models have.
- **Answers aren't streamed.** An answer that is lost on the way is asked for again, and may be billed twice.
- **Context compaction and plan limits are untested with Claude Code.** The longest run so far took 3 hours.
- **Agents that Harbor installs in the container** need a network route to their provider, and may
  not start in an image without the usual system folders. None has been tried.
- **The Claude Code version isn't pinned,** so record it with a result.
- **Containers isolate less than VMs.** They share this computer's kernel.
- Emulators run in the grader's container, on movies made by untrusted code. A movie that
  took over an emulator could write the reward. `nix run .#grader` has the same gap, on the host.
