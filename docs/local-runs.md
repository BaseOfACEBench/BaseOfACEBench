# Running locally

Needs Linux with KVM. No root access or network setup is required.

```sh
nix build .#task-gameboy-overrun
nix run .#local-vm-gameboy -- --task ./result --run-dir runs/001            # a shell
nix run .#local-vm-gameboy -- --task ./result --run-dir runs/002 -- 'ls /task'
```

Everything after `--` is passed to the guest's shell, as with `ssh`. When the
command ends, the VM is destroyed. The run directory keeps:

| File | Contents |
|---|---|
| `run.json` | [What defines this run](runs.md): ROM and BIOS hashes, VM image, resources, command |
| `submission.tar` | The agent's `~/submission`, if it made one |
| `network.jsonl` | Every request to the package proxy |
| `console.log`, `qemu.log`, `proxy.log` | Diagnostics |

Grade the answer with `nix run .#grader -- grade ./result runs/001/submission.tar`.
This starts another VM to run the agent's `solve` program, with `--no-network`,
which removes the package proxy too.

## How isolation works

- QEMU's user networking runs with `restrict=on`. The only exceptions are SSH
  from this host and the package proxy, which the guest sees as
  `ace-cache:8080`.
- The VM boots the real disk image on a throwaway overlay. Don't use NixOS's
  `build.vm` instead: it shares the host's Nix store, which contains solutions.
- The SSH key is generated for each run.

After changing any of this, run `nix run .#isolation-test`. It needs internet
access on the host, so it is not part of `nix flake check`.
