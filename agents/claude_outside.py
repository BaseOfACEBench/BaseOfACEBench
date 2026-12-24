"""A Harbor agent: Claude Code outside the task container, acting only inside it.

Claude Code runs on this computer with its own login, and all its built-in tools are off
except subagents. Its only other tools are the two below, which act in the container. So
no login or model provider is reachable from the container, and the agent can't touch its
own harness or logs.

Two things keep it off this computer: the run stops if Claude Code reports any other
tool, and Claude Code runs in a bubblewrap sandbox that hides everything but its login.
"""

import asyncio
import json
import os
import re
import secrets
import shlex
import shutil
import tempfile
import time
import tomllib
from pathlib import Path

import uvicorn
from harbor.agents.base import BaseAgent
from harbor.agents.capabilities import AgentCapabilities
from harbor.models.agent.context import AgentContext
from mcp.server.mcpserver import Image, MCPServer
from starlette.responses import Response

# Otherwise Podman adds a notice with a path on this computer to every command's output.
os.environ.setdefault("PODMAN_COMPOSE_WARNING_LOGS", "false")

MAX_OUTPUT = 30_000
MAX_IMAGE = 5 << 20
MAX_TIMEOUT = 3600
MAX_FAILURES = 5  # In a row, without any progress in between.
MAX_IDLE_STOPS = 3  # In a row, without using a tool in between.
TOOLS = {"mcp__sandbox__bash", "mcp__sandbox__view_image"}
# Claude Code reports its subagent tool under its old name.
BUILTIN = {"Agent", "Task"}
ABOUT = (
    "Your tools act in the task's container, as described in the task. Use "
    "mcp__sandbox__bash for everything there, including reading and writing files. "
    "The working directory and system shown elsewhere in this prompt are not the "
    "container's. Subagents share the container and have the same tools."
)


class SetupError(RuntimeError):
    pass


def shorten(text):
    if len(text) <= MAX_OUTPUT:
        return text
    half = MAX_OUTPUT // 2
    return f"{text[:half]}\n[... {len(text) - 2 * half} characters left out ...]\n{text[-half:]}"


def without_podman_error(text):
    """Podman ends a failed command's output with its own call, which has paths on this computer."""
    return re.sub(r"\n?Error: executing \S*docker-compose .*\Z", "", text, flags=re.S)


def check_start(event):
    """Stop unless Claude Code has exactly the tools we gave it."""
    tools = set(event["tools"])
    if not TOOLS <= tools or tools - TOOLS - BUILTIN:
        raise SetupError(f"unexpected tools: {sorted(tools)}")
    if [s["name"] for s in event["mcp_servers"]] != ["sandbox"]:
        raise SetupError(f"unexpected MCP servers: {event['mcp_servers']}")
    if any(p.get("path") != "builtin" for p in event.get("plugins", [])):
        raise SetupError("unexpected plugins")


def private_strings():
    """Details of the account, which Claude Code tells the model. Kept out of the logs."""
    try:
        account = json.loads((Path.home() / ".claude.json").read_text())["oauthAccount"]
    except (OSError, ValueError, KeyError):
        return []
    # Longest first, as one can contain another.
    return sorted((v for v in account.values() if isinstance(v, str) and ("@" in v or re.fullmatch(r"[0-9a-f-]{36}", v))),
                  key=len, reverse=True)


class ClaudeOutside(BaseAgent):
    capabilities = AgentCapabilities(resume=True)

    @staticmethod
    def name():
        return "claude-outside"

    def __init__(self, *args, claude="claude", effort=None, max_budget_usd=None, **kwargs):
        super().__init__(*args, **kwargs)
        self.claude = str(Path(shutil.which(claude) or claude).resolve())
        self.effort, self.max_budget_usd = effort, max_budget_usd
        self.private = private_strings()
        self.stage = -1  # Which of the task's stages is running.
        self.session, self.spent, self.totals, self.before = None, 0, {}, {}
        # Claude Code's sessions are only for resuming. They name the account, so they aren't kept.
        self.sessions = tempfile.TemporaryDirectory()

    def version(self):
        return None

    async def setup(self, environment):
        for program in ("bwrap", self.claude):
            if not shutil.which(program):
                raise SetupError(f"{program} not found")

    def _redact(self, text):
        for value in self.private:
            text = text.replace(value, "[account]")
        return text

    def _server(self, environment, token):
        server = MCPServer("sandbox")

        @server.tool()
        async def bash(command: str, timeout_seconds: int = 120):
            """Run a shell command in the task's container and return its output.

            Each call is a new shell, starting in the home directory. For slow work, raise
            timeout_seconds (at most 3600), or start it in the background with its output
            in a file: `nohup ... > log 2>&1 &`.
            """
            limit = max(1, min(timeout_seconds, MAX_TIMEOUT))
            # `timeout` ends the command in the container too, not only our wait for it.
            result = await environment.exec(
                f"timeout -k 5 {limit} bash -c {shlex.quote(command)}", timeout_sec=limit + 30)
            output = "\n".join(t for t in map(without_podman_error, (result.stdout or "", result.stderr or "")) if t)
            return shorten(output) + (f"\n[exit code {result.return_code}]" if result.return_code else "")

        @server.tool()
        async def view_image(path: str):
            """Look at a PNG or JPEG file in the task's container, such as a screenshot."""
            with tempfile.TemporaryDirectory() as tmp:
                local = Path(tmp) / "image"
                await environment.download_file(path, local)
                data = local.read_bytes()
            kind = {b"\x89PNG": "png", b"\xff\xd8\xff\xe0": "jpeg", b"\xff\xd8\xff\xe1": "jpeg"}.get(data[:4])
            if not kind or len(data) > MAX_IMAGE:
                raise ValueError("not a PNG or JPEG file under 5 MB")
            return Image(data=data, format=kind)

        # By default, idle sessions end after half an hour, which one slow command can take.
        app = server.streamable_http_app(session_idle_timeout=None)

        async def guarded(scope, receive, send):
            """Other programs on this computer can reach the port, so ask for the token."""
            if scope["type"] == "http" and dict(scope["headers"]).get(b"authorization") != f"Bearer {token}".encode():
                await Response(status_code=401)(scope, receive, send)
            else:
                await app(scope, receive, send)

        return uvicorn.Server(uvicorn.Config(guarded, host="127.0.0.1", port=0, log_level="warning"))

    def _command(self, work, port, token):
        home, config = "/home/agent", Path.home() / ".claude"
        sandbox = [
            "bwrap", "--unshare-all", "--share-net", "--die-with-parent", "--clearenv",
            "--ro-bind", "/nix/store", "/nix/store", "--ro-bind", "/etc", "/etc",
            "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp", "--tmpfs", home,
            "--bind", str(work), "/work", "--chdir", "/work",
            # The real folder, so that Claude Code can renew its login as usual.
            "--bind", str(config), f"{home}/.claude",
        ]
        for name in ("/run/current-system", "/run/systemd/resolve", "/run/nscd"):
            sandbox += ["--ro-bind-try", name, name]
        for entry in sorted(config.iterdir()):
            if entry.name == "projects":
                sandbox += ["--bind", self.sessions.name, f"{home}/.claude/projects"]
            elif entry.is_dir() and not entry.is_symlink():
                sandbox += ["--tmpfs", f"{home}/.claude/{entry.name}"]
        if (config / "history.jsonl").exists():
            sandbox += ["--ro-bind", "/dev/null", f"{home}/.claude/history.jsonl"]
        env = {
            "HOME": home, "USER": "agent", "PATH": "/run/current-system/sw/bin",
            "CLAUDE_CODE_DISABLE_AUTO_MEMORY": "1", "DISABLE_AUTOUPDATER": "1",
            "MCP_TOOL_TIMEOUT": str((MAX_TIMEOUT + 60) * 1000), "ACE_TOKEN": token,
            # Otherwise it gives up on a command after 5 minutes without output.
            "CLAUDE_CODE_MCP_TOOL_IDLE_TIMEOUT": str((MAX_TIMEOUT + 60) * 1000),
        }
        for key, value in env.items():
            sandbox += ["--setenv", key, value]
        servers = {"mcpServers": {"sandbox": {
            "type": "http", "url": f"http://127.0.0.1:{port}/mcp",
            "headers": {"Authorization": "Bearer ${ACE_TOKEN}"}}}}
        command = [
            self.claude, "--print", "--verbose", "--output-format", "stream-json",
            "--model", self.model_name.split("/")[-1],
            "--tools", "Agent", "--allowedTools", ",".join(sorted(TOOLS | {"Agent"})),
            "--disallowedTools", "WebSearch,WebFetch,Bash,Read,Edit,Write", "--permission-mode", "dontAsk",
            "--mcp-config", json.dumps(servers), "--strict-mcp-config",
            "--setting-sources", "", "--disable-slash-commands", "--append-system-prompt", ABOUT,
        ]
        if self.effort:
            command += ["--effort", str(self.effort)]
        if self.max_budget_usd:
            # Each start counts its budget from zero.
            command += ["--max-budget-usd", str(max(0.001, float(self.max_budget_usd) - self.spent))]
        if self.session:
            command += ["--resume", self.session]
        return sandbox + command

    async def _grade(self, environment, state):
        """When the submission's payload runs, by the grader that the agent has too. None if it fails."""
        files = await environment.exec("find submission -type f -exec sha1sum {} + | sort", timeout_sec=120)
        if files.stdout != state["graded"]:
            state["graded"] = files.stdout
            result = await environment.exec(
                "test -e submission/solve && timeout 7200 acekit grade /task submission 2> /dev/null", timeout_sec=7300)
            try:
                report = json.loads(without_podman_error(result.stdout or ""))
            except ValueError:
                report = {}
            state["payload_seconds"] = report.get("payload_seconds")
        return state["payload_seconds"]

    async def resume(self, instruction, environment, context: AgentContext):
        """The next stage, in the same conversation. Harbor calls `run` instead for a fresh one."""
        await self._run_stage(instruction, environment, context)

    async def run(self, instruction, environment, context: AgentContext):
        self.session = None
        await self._run_stage(instruction, environment, context)

    async def _run_stage(self, instruction, environment, context: AgentContext):
        self.stage += 1
        token = secrets.token_urlsafe(32)
        server = self._server(environment, token)
        serving = asyncio.create_task(server.serve())
        process = None
        started = time.monotonic()
        # Harbor enforces this limit but doesn't tell the agent. Its timeout multipliers aren't counted.
        task = tomllib.loads((environment.environment_dir.parent / "task.toml").read_text())
        stage = task["steps"][self.stage]
        time_limit = stage["agent"]["timeout_sec"]
        until_solved = self.stage == 0  # The other stage improves a solve, so it takes all its time.
        try:
            while not server.started:
                if serving.done():
                    raise SetupError("the tool server did not start")
                await asyncio.sleep(0.05)
            port = server.servers[0].sockets[0].getsockname()[1]
            log = self.logs_dir / f"claude-{stage['name']}.jsonl"
            with (tempfile.TemporaryDirectory() as work,
                  open(log.with_suffix(".stderr"), "w") as errors):
                state = {"log": log, "usage": {}, "turns": 0, "resumed": 0, "stops": [],
                         "graded": None, "payload_seconds": None}
                self.before = self.totals if self.session else {}
                failures, idle, prompt = 0, 0, instruction
                while True:
                    state.update(limit=None, result=None, progress=False, acted=False)
                    process = await asyncio.create_subprocess_exec(
                        *self._command(work, port, token),
                        stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE,
                        stderr=errors, limit=64 << 20)
                    process.stdin.write(prompt.encode())
                    process.stdin.close()
                    await self._follow(process, context, state)
                    await process.wait()
                    result = state["result"]
                    if result and (result.get("subtype") == "error_max_budget_usd" or result.get("stop_reason") == "refusal"):
                        return
                    if result and not result.get("is_error"):
                        # The model thinks it is done, or gave up. Only a first solve ends a stage early.
                        stop = {"seconds": round(time.monotonic() - started), "cost_usd": context.cost_usd,
                                "turns": context.metadata["turns"]}
                        stop["payload_seconds"] = await self._grade(environment, state)
                        state["stops"].append(stop)
                        idle = 0 if state["acted"] else idle + 1
                        if (until_solved and stop["payload_seconds"] is not None) or idle >= MAX_IDLE_STOPS:
                            return
                        if self.max_budget_usd and self.spent >= float(self.max_budget_usd):
                            context.metadata["ended"] = "budget spent"
                            return
                        failures = 0
                        state["resumed"] += 1
                        left = max(0, time_limit - (time.monotonic() - started))
                        status = ("There is no submission that passes `acekit grade`" if stop["payload_seconds"] is None
                                  else f"Your submission passes, and its payload runs at {stop['payload_seconds']:.3f} s")
                        prompt = (f"{status}. You have {int(left // 3600)} h {int(left % 3600 // 60)} min left. "
                                  "Keep working on the task.")
                        continue
                    # The usage limit, or a lost connection. Go on in the same session.
                    failures = 0 if state["progress"] else failures + 1
                    if not self.session or failures >= MAX_FAILURES:
                        raise RuntimeError(f"claude failed: {self._redact(str(result and result.get('result')))[:500]}")
                    wait = 30 * 2 ** failures
                    if state["limit"]:
                        wait = max(wait, state["limit"] - time.time() + 60)
                    self.logger.warning("claude stopped early; resuming in %d s", wait)
                    await asyncio.sleep(wait)
                    state["resumed"] += 1
                    prompt = "You were interrupted by a technical problem. Continue where you left off."
        finally:  # Also when Harbor's time limit cancels this.
            if process and process.returncode is None:
                process.kill()
                await process.wait()
            server.should_exit = True
            await asyncio.wait([serving], timeout=10)

    async def _follow(self, process, context, state):
        """Save every event, check the first one, and record what the run cost."""
        checked = False
        with open(state["log"], "a") as log:
            async for line in process.stdout:
                text = line.decode(errors="replace")
                log.write(self._redact(text))
                log.flush()
                try:
                    event = json.loads(text)
                except ValueError:
                    continue
                kind = event.get("type")
                if kind == "system" and event.get("subtype") == "init":
                    check_start(event)
                    checked = True
                    self.session = event["session_id"]
                elif kind == "assistant":
                    if not checked:
                        raise SetupError("Claude Code did not report its tools")
                    message = event["message"]
                    if message.get("model") != "<synthetic>":  # Made by Claude Code, such as errors.
                        state["progress"] = True
                        state["acted"] |= any(c.get("type") == "tool_use" for c in message["content"])
                    # A message comes in several events. The last has its latest counts.
                    state["usage"][message["id"]] = message["usage"]
                    self._count(state["usage"].values(), context)
                    context.metadata = {"ended": "stopped early, so output tokens are too low",
                                        "resumed": state["resumed"], "stops": state["stops"]}
                elif kind == "rate_limit_event":
                    info = event.get("rate_limit_info") or {}
                    if info.get("status") == "rejected":
                        state["limit"] = info.get("resetsAt")
                elif kind == "result":
                    state["result"] = event
                    self._record(event, context, state)

    def _count(self, usages, context):
        def total(name):
            return sum(u.get(name) or 0 for u in usages)
        context.n_cache_tokens = total("cache_read_input_tokens")
        context.n_input_tokens = total("input_tokens") + total("cache_creation_input_tokens") + context.n_cache_tokens
        context.n_output_tokens = total("output_tokens")

    def _record(self, result, context, state):
        # Per model, because the plain `usage` leaves out subagents.
        names = {"inputTokens": "input_tokens", "outputTokens": "output_tokens",
                 "cacheReadInputTokens": "cache_read_input_tokens",
                 "cacheCreationInputTokens": "cache_creation_input_tokens"}
        # After a resume these include everything before it, so also the stage before.
        # `num_turns` doesn't.
        models = result.get("modelUsage") or {}
        self.totals = {new: sum(u.get(old) or 0 for u in models.values()) for old, new in names.items()}
        self.totals["cost"] = result.get("total_cost_usd") or 0
        stage = {k: v - self.before.get(k, 0) for k, v in self.totals.items()}
        self._count([stage], context)
        self.spent += stage["cost"] - (context.cost_usd or 0)
        context.cost_usd = stage["cost"]  # At API prices, also with a subscription.
        state["turns"] += result.get("num_turns") or 0
        context.metadata = {"turns": state["turns"], "ended": result.get("subtype"),
                            "stop_reason": result.get("stop_reason"), "safety_stops": result.get("safety_stops"),
                            "models": sorted(models), "resumed": state["resumed"], "stops": state["stops"]}
