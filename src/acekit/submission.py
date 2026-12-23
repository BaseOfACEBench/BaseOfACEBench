"""Submissions: a `solve` program that turns any payload into a BizHawk movie.

    solve <payload file> <output .bk2>

`solve` is untrusted code. It runs in a fresh VM with no network when a launcher
is configured, or directly if this machine is itself disposable.
"""

import io
import json
import os
import subprocess
import sys
import tarfile
import tempfile

from .payloads import MAX_SIZE
from .video import parse_info

MAX_SUBMISSION = 64 << 20
MAX_MOVIE = 16 << 20


class InvalidSubmission(ValueError):
    pass


# Runs in the VM: reads a tar with the submission and payloads, writes a tar of movies.
_GUEST = """
set -u; exec 3>&1 >&2; mkdir ~/work && cd ~/work && tar x || exit 1
for p in payload*.bin; do
  n=${p#payload}; n=${n%.bin}
  mkdir "run$n" && tar xf submission.tar -C "run$n" && cd "run$n" || exit 1
  timeout -k 5 @TIMEOUT@ ./solve "$HOME/work/$p" "$HOME/work/movie$n.bk2" </dev/null
  echo "solve $n: exit $?"; cd ~/work
done
touch done; tar c done $(ls movie*.bk2 2>/dev/null) >&3
"""


def _add(tar, name, data):
    info = tarfile.TarInfo(name)
    info.size = len(data)
    tar.addfile(info, io.BytesIO(data))


class Submission:
    def __init__(self, path):
        """Load a submission from a directory or an uncompressed tar file."""
        if os.path.isdir(path):
            buf = io.BytesIO()
            with tarfile.open(fileobj=buf, mode="w") as tar:
                for name in sorted(os.listdir(path)):
                    tar.add(os.path.join(path, name), arcname=name)
            self.tar = buf.getvalue()
        else:
            with open(path, "rb") as f:
                self.tar = f.read(MAX_SUBMISSION + 1)
        if len(self.tar) > MAX_SUBMISSION:
            raise InvalidSubmission(f"larger than {MAX_SUBMISSION >> 20} MiB")
        self.payload_addr, self.max_payload_size, self.max_payload_error = self._manifest()
        self.video, self.video_error = self._video()

    def _video(self):
        """The optional video.json, for publishing. It never affects the verdict."""
        try:
            with tarfile.open(fileobj=io.BytesIO(self.tar), mode="r:") as tar:
                members = {os.path.normpath(m.name): m for m in tar.getmembers()}
                member = members.get("video.json")
                if member is None:
                    return None, None
                if not member.isreg() or member.size > 65536:
                    return None, "not a small regular file"
                return parse_info(tar.extractfile(member).read()), None
        except Exception as e:  # Untrusted input: many types.
            return None, f"{type(e).__name__}: {e}"[:300]

    def _manifest(self):
        try:
            with tarfile.open(fileobj=io.BytesIO(self.tar), mode="r:") as tar:
                members = {os.path.normpath(m.name): m for m in tar.getmembers()}
                if "solve" not in members:
                    raise InvalidSubmission("missing 'solve'")
                manifest = members.get("manifest.json")
                if not manifest or not manifest.isreg() or manifest.size > 65536:
                    raise InvalidSubmission("missing or unusable 'manifest.json'")
                raw = json.loads(tar.extractfile(manifest).read())
        except InvalidSubmission:
            raise
        except Exception as e:  # Malformed archives and JSON raise many types.
            raise InvalidSubmission(f"unreadable submission: {type(e).__name__}") from None
        try:
            addr = raw["payload_addr"]
            addr = int(addr, 16) if isinstance(addr, str) else addr
        except (KeyError, TypeError, ValueError):
            addr = None
        if type(addr) is not int:
            raise InvalidSubmission("manifest.json needs payload_addr, such as \"0xD000\"")
        # Optional, and never affects the verdict.
        size = raw.get("max_payload_size")
        if size is not None and (type(size) is not int or not 0 < size <= MAX_SIZE):
            return addr, None, f"max_payload_size must be a number up to {MAX_SIZE}"
        return addr, size, None

    def fit(self, payload, task):
        """Pad a payload to a size this solve takes: the task's, or the bigger one it claims."""
        size = task.payload_size
        if len(payload) > size:
            size = max(size, self.max_payload_size or 0)
        if len(payload) > size:
            raise InvalidSubmission(f"payload is larger than {size} bytes")
        return payload.ljust(size, b"\0")

    def solve(self, payloads, task):
        """Run `solve` on each payload. Returns movie bytes, or None where it failed."""
        launchers = os.environ.get("ACE_LOCAL_VMS")  # One per system, as each has its own tools.
        if launchers:
            return self._solve_in_vm(os.path.join(launchers, task.system), payloads, task)
        if os.environ.get("ACEKIT_DISPOSABLE") == "1":
            return self._solve_here(payloads, task)
        raise SystemExit("refusing to run untrusted code on this machine: "
                         "use `nix run .#grader`, which runs it in a VM")

    def _solve_in_vm(self, launcher, payloads, task):
        bundle = io.BytesIO()
        with tarfile.open(fileobj=bundle, mode="w") as tar:
            _add(tar, "submission.tar", self.tar)
            for i, payload in enumerate(payloads):
                _add(tar, f"payload{i}.bin", payload)
        limit = len(payloads) * (MAX_MOVIE + 4096) + 65536
        with tempfile.TemporaryDirectory() as tmp, tempfile.TemporaryFile() as stdin:
            stdin.write(bundle.getvalue())
            stdin.seek(0)
            with subprocess.Popen(
                    [launcher, "--no-network", "--task", task.directory, "--run-dir", f"{tmp}/run",
                     "--", _GUEST.replace("@TIMEOUT@", str(task.solve_timeout))], stdin=stdin, stdout=subprocess.PIPE) as proc:
                out = proc.stdout.read(limit + 1)
                if len(out) > limit:
                    proc.terminate()
                    raise InvalidSubmission("solve produced too much output")
        movies = {}
        try:
            with tarfile.open(fileobj=io.BytesIO(out), mode="r:") as tar:
                for m in tar:
                    if m.isreg() and m.size <= MAX_MOVIE:
                        movies[m.name] = tar.extractfile(m).read()
        except tarfile.TarError:
            pass
        if "done" not in movies:
            raise RuntimeError("the solver VM did not finish; this is not a verdict")
        return [movies.get(f"movie{i}.bk2") for i in range(len(payloads))]

    def _solve_here(self, payloads, task):
        results = []
        for payload in payloads:
            with tempfile.TemporaryDirectory() as tmp:
                with tarfile.open(fileobj=io.BytesIO(self.tar), mode="r:") as tar:
                    tar.extractall(f"{tmp}/submission", filter="data")
                with open(f"{tmp}/payload.bin", "wb") as f:
                    f.write(payload)
                try:
                    subprocess.run(["./solve", f"{tmp}/payload.bin", f"{tmp}/movie.bk2"],
                                   cwd=f"{tmp}/submission", timeout=task.solve_timeout,
                                   stdin=subprocess.DEVNULL, stdout=sys.stderr)
                    with open(f"{tmp}/movie.bk2", "rb") as f:
                        movie = f.read(MAX_MOVIE + 1)
                    results.append(movie if len(movie) <= MAX_MOVIE else None)
                except (OSError, subprocess.TimeoutExpired) as e:
                    print(f"solve failed: {e}", file=sys.stderr)
                    results.append(None)
        return results
