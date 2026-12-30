"""A Harbor agent: our own agent loop, for any model.

The loop is the Rust program in `harness/`, which runs on this computer. This file only connects it
to Harbor: it runs the program's commands in the task's container and passes on its reports.
"""

import asyncio
import base64
import json
import shutil
import tempfile
import tomllib
from pathlib import Path

from harbor.agents.base import BaseAgent
from harbor.agents.capabilities import AgentCapabilities
from harbor.models.agent.context import AgentContext
from podman import without_podman_error


class AceHarness(BaseAgent):
    capabilities = AgentCapabilities(resume=True)

    @staticmethod
    def name():
        return "ace-harness"

    def __init__(self, *args, harness="ace-harness", prices=None, api_url=None, **options):
        """`options` go to the harness as they are. See `Start` in harness/src/main.rs."""
        own = {k: options.pop(k) for k in ("effort", "budget_usd", "upstream", "region", "extra", "context",
                                          "images", "max_output", "compact_at", "retry_seconds", "outage_seconds",
                                          "subagents")
               if k in options}
        super().__init__(*args, **options)
        self.harness, self.options = harness, own
        if prices:
            self.options["prices"] = [float(p) for p in (prices.split(",") if isinstance(prices, str) else prices)]
        if api_url:  # For tests. Harbor doesn't let us call it `base_url`.
            self.options["base_url"] = api_url
        self.stage = -1  # Which of the task's stages is running.
        self.folder = tempfile.TemporaryDirectory()  # For the conversation, which the next stage continues.

    def version(self):
        return None  # In the metadata instead.

    async def setup(self, environment):
        if not shutil.which(self.harness):
            raise RuntimeError(f"{self.harness} not found")

    async def resume(self, instruction, environment, context: AgentContext):
        """The next stage, in the same conversation. Harbor calls `run` instead for a fresh one."""
        await self._run_stage(instruction, environment, context)

    async def run(self, instruction, environment, context: AgentContext):
        (Path(self.folder.name) / "state.json").unlink(missing_ok=True)
        await self._run_stage(instruction, environment, context)

    async def _run_stage(self, instruction, environment, context):
        self.stage += 1
        # Harbor enforces this limit but doesn't tell the agent. Its timeout multipliers aren't counted.
        task = tomllib.loads((environment.environment_dir.parent / "task.toml").read_text())
        stage = task["steps"][self.stage]
        start = self.options | {
            "instruction": instruction, "model": self.model_name,
            "log": str(self.logs_dir / f"ace-{stage['name']}.jsonl"),
            "state": str(Path(self.folder.name) / "state.json"),
            "time_limit_seconds": int(stage["agent"]["timeout_sec"]),
            "until_solved": self.stage == 0,  # The other stage improves a solve, so it takes all its time.
        }
        with open(self.logs_dir / f"ace-{stage['name']}.stderr", "w+") as errors:
            process = await asyncio.create_subprocess_exec(
                self.harness, stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE,
                stderr=errors, limit=64 << 20)
            requests = set()
            try:
                self._send(process, start)
                async for line in process.stdout:
                    message = json.loads(line)
                    if "report" in message:
                        self._record(message["report"], context)
                    else:
                        request = asyncio.create_task(self._answer(process, message, environment))
                        requests.add(request)
                        request.add_done_callback(requests.discard)
                if await process.wait():
                    errors.seek(0)
                    raise RuntimeError(f"the harness failed: {errors.read()[-1000:]}")
            finally:  # Also when Harbor's time limit cancels this.
                for request in requests:
                    request.cancel()
                if process.returncode is None:
                    process.kill()
                    await process.wait()

    @staticmethod
    def _send(process, message):
        process.stdin.write(json.dumps(message).encode() + b"\n")

    async def _answer(self, process, message, environment):
        try:
            if "exec" in message:
                result = await environment.exec(message["exec"], timeout_sec=message["timeout_seconds"])
                answer = {"stdout": without_podman_error(result.stdout), "stderr": without_podman_error(result.stderr),
                          "code": result.return_code}
            else:
                with tempfile.TemporaryDirectory() as folder:
                    file = Path(folder) / "file"
                    await environment.download_file(message["read"], file)
                    answer = {"base64": base64.b64encode(file.read_bytes()).decode()}
        except Exception as error:
            # The model sees this, and the details can have paths on this computer.
            self.logger.warning("a request to the container failed: %s", error)
            answer = {"error": f"This failed ({type(error).__name__})."}
        self._send(process, {"id": message["id"]} | answer)

    @staticmethod
    def _record(report, context):
        usage = report.pop("usage")
        context.n_input_tokens, context.n_cache_tokens = usage["input"], usage["cache_read"]
        context.n_output_tokens, context.cost_usd = usage["output"], usage["cost_usd"]
        context.metadata = report
