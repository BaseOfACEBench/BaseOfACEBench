# Your environment

You are the user `agent` in a disposable NixOS virtual machine.

- `/task` holds the game and `task.json`, read-only.
- `/etc/ace/docs/` holds these documents, including one for the console.
- Write your answer to `~/submission.json`. It is collected when the run ends.

Common tools are installed. To get others from nixpkgs:

```sh
nix shell nixpkgs#lua -c lua -v
```

There is no internet access. Only prebuilt packages from one nixpkgs release are
available, so building something that downloads its source will fail. Python
packages work the same way:

```sh
nix shell --impure --expr 'with import <nixpkgs> {}; python3.withPackages (p: [ p.scipy ])'
```
