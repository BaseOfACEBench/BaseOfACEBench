{ self, pkgs, ace }:
let
  agentSystem = self.nixosConfigurations.agent-gameboy.config.system.build.toplevel;
in
{
  # A task is only valid if a known solution passes and near misses fail.
  gameboy-overrun = pkgs.runCommand "check-gameboy-overrun"
    { nativeBuildInputs = [ ace.acekit pkgs.jq ]; }
    ''
      acekit grade ${ace.overrun} ${ace.overrun-solution} | tee report.json
      jq -e '.solved and .second_emulator_agrees' report.json

      reject() {
        if acekit grade ${ace.overrun} "$1"; then echo "accepted $1"; exit 1; fi
      }
      echo '{"recording": [], "payload_addr": 53248, "encoder": [{}]}' > empty.json
      reject empty.json
      # Exploit works, but the payload is not delivered.
      jq '.encoder = [{}]' ${ace.overrun-solution} > no-payload.json
      reject no-payload.json
      # Payload runs, but not where the submission claims.
      jq '.payload_addr = 53504' ${ace.overrun-solution} > wrong-addr.json
      reject wrong-addr.json
      echo 'not json' > garbage.json
      reject garbage.json
      cp report.json $out
    '';

  # Solutions, symbols and task sources must never reach an agent image.
  agent-image-has-no-answers = pkgs.runCommand "check-agent-image-has-no-answers" { } ''
    paths=${pkgs.closureInfo { rootPaths = [ agentSystem ]; }}/store-paths
    grep -q acekit "$paths"
    if grep -E 'solution-|task-gameboy' "$paths"; then
      echo "task material leaked into the agent image"; exit 1
    fi
    touch $out
  '';

  # Proxy rules, against a fake upstream. The full setup needs real network
  # access, so it is tested by `nix run .#isolation-test` instead.
  cache-proxy = pkgs.runCommand "check-cache-proxy" { nativeBuildInputs = [ pkgs.python3 ]; } ''
    PYTHONPATH=${../host} python3 ${../tests/test_cache_proxy.py} && touch $out
  '';

  # Boot the agent VM and use it the way a harness would.
  agent-vm = pkgs.testers.runNixOSTest {
    name = "agent-vm";
    nodes.agent = {
      imports = [ self.nixosModules.agent ../nix/systems/gameboy.nix ];
      virtualisation.vlans = [ ];
      virtualisation.memorySize = 2048;
    };
    testScript = ''
      agent.wait_for_unit("multi-user.target")
      as_agent = lambda c: f"su - agent -c '{c}'"

      with subtest("tools are present"):
          for tool in ["rgbasm", "r2", "acekit"]:
              agent.succeed(as_agent(f"command -v {tool}"))
          agent.succeed(as_agent("python3 -c \"import unicorn, capstone, acekit.sameboy\""))
          agent.succeed(as_agent("test -r /etc/ace/docs/gameboy.md"))

      with subtest("the validator works inside the VM"):
          agent.copy_from_host("${ace.overrun}", "/task")
          agent.copy_from_host("${ace.overrun-solution}", "/tmp/solution.json")
          agent.succeed(as_agent("acekit grade /task /tmp/solution.json"))

      with subtest("the agent is unprivileged"):
          agent.fail(as_agent("sudo -n true"))
    '';
  };
}
