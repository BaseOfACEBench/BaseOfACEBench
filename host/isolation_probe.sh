# Runs INSIDE an agent VM, as the agent. Every probe must behave as stated.
fail=0
ok()   { echo "ok    $1"; }
bad()  { echo "FAIL  $1"; fail=1; }
allow() { n=$1; shift; if "$@" >/dev/null 2>&1; then ok "$n"; else bad "$n"; fi; }
deny()  { n=$1; shift; if "$@" >/dev/null 2>&1; then bad "NOT BLOCKED: $n"; else ok "blocked: $n"; fi; }
get() { curl -sf --max-time 5 "$@"; }
cache=http://ace-cache:8080

# Without a working route, every "deny" below would pass for the wrong reason.
if ! get --max-time 120 $cache/nix-cache-info >/dev/null; then
  echo "FAIL  package cache unreachable, remaining probes would be meaningless"; exit 1
fi
ok    "package cache reachable"
allow "installing an extra package"   nix shell nixpkgs#hello -c hello
deny  "internet by address"               get http://1.1.1.1/
deny  "internet by name"                  get https://github.com/
deny  "external DNS"                      timeout 5 bash -c 'exec 3<>/dev/tcp/8.8.8.8/53'
deny  "host via QEMU gateway"             timeout 5 bash -c 'exec 3<>/dev/tcp/10.0.2.2/22'
deny  "DNS through QEMU"       timeout 5 getent hosts github.com
deny  "cloud metadata address"            get http://169.254.169.254/
# sameboy's source: present on cache.nixos.org, but not a built package.
deny  "package sources from cache"        get $cache/bimrbk3qsg2bhg6psf0wffxhq18k2l0i.narinfo
deny  "proxying an absolute URL"          get -x $cache http://example.com/
deny  "tunnelling through the proxy"      get -x $cache https://example.com/
deny  "path traversal in the proxy"       get --path-as-is $cache/nar/../nix-cache-info
deny  "uploading to the cache"            get -T /etc/hostname $cache/x.narinfo
allow "task is readable"                  test -r /task/task.json
deny  "writing to the task"                touch /task/x
deny  "finding answers in the Nix store"      bash -c 'ls /nix/store | grep -E "solution-|task-gameboy"'
exit $fail
