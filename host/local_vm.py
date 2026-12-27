"""Run one agent VM on this machine, isolated from the network and the host.

The guest gets a throwaway disk, a read-only task directory, SSH from this host,
and a connection to the package proxy. Nothing else.
"""

import argparse
import hashlib
import json
import os
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

MAX_SUBMISSION = 64 << 20
CACHE_ADDR = "10.0.2.100:8080"  # Must match ace.packageCache in nix/agent.nix.


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def wait_for(what, ready, procs, timeout):
    deadline = time.monotonic() + timeout
    while not ready():
        for name, proc in procs.items():
            if proc.poll() is not None:
                sys.exit(f"{name} exited early with status {proc.returncode}")
        if time.monotonic() > deadline:
            sys.exit(f"timed out waiting for {what}")
        time.sleep(0.25)


def sha1(path):
    with open(path, "rb") as f:
        return hashlib.file_digest(f, "sha1").hexdigest()


def task_files(spec):
    """The files that task.json names. A game with discs has several, and so does the BIOS of the DS."""
    bios = spec.get("bios") or []
    return [spec["rom"], *spec["rom"].get("files", []), *(bios if isinstance(bios, list) else [bios])]


def describe(task, args, env):
    """Everything that defines this run. Refuses a task whose files are not the right ones."""
    spec = json.loads((task / "task.json").read_text())
    files = {f.name: sha1(f) for f in sorted(task.iterdir())}
    for file in task_files(spec):
        if files.get(file["file"]) != file["sha1"].lower():
            sys.exit(f"{file['file']} is missing or is not the file that task.json names")
    return {"task": spec, "files_sha1": files, "image": env["ACE_IMAGE"], "memory_mib": args.memory,
            "cores": args.cores, "disk": args.disk, "package_proxy": not args.no_network,
            "command": args.command}


def main():
    env = os.environ
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--task", required=True, type=Path, help="public task directory")
    p.add_argument("--run-dir", required=True, type=Path, help="new directory for logs and results")
    p.add_argument("--memory", default="4096", help="MiB")
    p.add_argument("--cores", default="4")
    p.add_argument("--disk", default="20G", help="virtual disk size")
    p.add_argument("--no-network", action="store_true", help="also remove the package proxy")
    p.add_argument("command", nargs="*", help="command to run in the VM (default: a shell)")
    args = p.parse_args()

    task = args.task.resolve(strict=True)
    if not (task / "task.json").is_file():
        sys.exit(f"{task} has no task.json")
    if "," in str(task):
        sys.exit("task path must not contain a comma")
    definition = describe(task, args, env)
    args.run_dir.mkdir(parents=True)  # Fails if it exists: runs are never overwritten.
    run = args.run_dir.resolve()
    (run / "run.json").write_text(json.dumps(definition, indent=2) + "\n")

    # Short path: Unix socket names are limited to about 100 bytes.
    tmp = Path(tempfile.mkdtemp(prefix="ace-"))
    procs = {}
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    try:
        key = tmp / "key"
        subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C", "", "-f", key], check=True)
        pubkey = key.with_suffix(".pub").read_text().strip()

        forward = ""
        if not args.no_network:
            sock = tmp / "cache.sock"
            procs["package proxy"] = subprocess.Popen(
                ["ace-cache-proxy", "--socket", sock, "--store-paths", env["ACE_STORE_PATHS"],
                 "--log", run / "network.jsonl"],
                stdin=subprocess.DEVNULL, stdout=open(run / "proxy.log", "w"), stderr=subprocess.STDOUT)
            wait_for("package proxy", sock.exists, procs, 600)
            forward = (f",guestfwd=tcp:{CACHE_ADDR}-cmd:"
                       f"{env['ACE_SOCAT']} STDIO UNIX-CONNECT:{sock}")

        disk = tmp / "disk.qcow2"
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw",
                        "-b", env["ACE_IMAGE"], disk, args.disk], check=True)
        nvram = tmp / "vars.fd"
        shutil.copyfile(env["ACE_OVMF_VARS"], nvram)
        nvram.chmod(0o600)

        port = free_port()
        # restrict=on drops everything the guest sends, except to the two
        # explicit forwards: SSH in from this host, and the package proxy out.
        net = (f"user,id=net0,restrict=on,ipv6=off,hostfwd=tcp:127.0.0.1:{port}-:22"
               f"{forward}")
        procs["VM"] = subprocess.Popen([
            "setpriv", "--no-new-privs", "qemu-system-x86_64", "-machine", "q35,accel=kvm", "-cpu", "host",
            "-m", args.memory, "-smp", args.cores, "-nodefaults", "-display", "none",
            # Not elevateprivileges=deny: it blocks setsid(), which QEMU needs to
            # start socat. setpriv above covers privilege elevation instead.
            "-sandbox", "on,obsolete=deny",
            "-drive", f"if=pflash,format=raw,readonly=on,file={env['ACE_OVMF_CODE']}",
            "-drive", f"if=pflash,format=raw,file={nvram}",
            "-drive", f"if=virtio,format=qcow2,file={disk}",
            "-netdev", net, "-device", "virtio-net-pci,netdev=net0",
            "-device", "virtio-rng-pci",
            "-virtfs", f"local,path={task},mount_tag=task,security_model=none,readonly=on",
            "-smbios", f"type=11,value=io.systemd.credential:ace.ssh-key={pubkey}",
            "-serial", f"file:{run / 'console.log'}",
        ], stdin=subprocess.DEVNULL, stdout=open(run / "qemu.log", "w"), stderr=subprocess.STDOUT)

        ssh = ["ssh", "-F", "none", "-i", str(key), "-p", str(port), "-o", "IdentitiesOnly=yes",
               "-o", "IdentityAgent=none", "-o", "StrictHostKeyChecking=no",
               "-o", "UserKnownHostsFile=/dev/null", "-o", "LogLevel=ERROR",
               "-o", "ConnectTimeout=5", "agent@127.0.0.1"]
        wait_for("SSH", lambda: subprocess.run(
            [*ssh, "true"], stdin=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0, procs, 900)
        print(f"VM ready. Logs: {run}", file=sys.stderr)

        status = subprocess.run([*ssh, *args.command]).returncode

        # ~/submission is the only thing that leaves the VM. It is untrusted, so it
        # stays packed.
        got = subprocess.run([*ssh, f"test -d submission && tar -C submission -c . | head -c {MAX_SUBMISSION + 1}"],
                             stdin=subprocess.DEVNULL, stdout=subprocess.PIPE).stdout
        if len(got) > MAX_SUBMISSION:
            print("submission is too large, ignored", file=sys.stderr)
        elif got:
            (run / "submission.tar").write_bytes(got)
            print(f"Saved {run / 'submission.tar'}", file=sys.stderr)
        sys.exit(status)
    finally:
        for proc in reversed(procs.values()):
            proc.kill()
            proc.wait()
        shutil.rmtree(tmp)


if __name__ == "__main__":
    main()
