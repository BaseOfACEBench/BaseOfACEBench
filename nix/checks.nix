{ self, pkgs, ace }:
let
  agentSystem = self.nixosConfigurations.agent-gameboy.config.system.build.toplevel;
  solverPython = ace.python.withPackages (_: [ ace.acekit-lib ]);
in
{
  # A task is only valid if a known solution passes and near misses fail.
  gameboy-overrun = pkgs.runCommand "check-gameboy-overrun"
    { nativeBuildInputs = [ ace.acekit pkgs.jq ]; ACEKIT_DISPOSABLE = "1"; }
    ''
      variant() { cp -r --no-preserve=mode ${ace.overrun-solution} "$1"; chmod +x "$1/solve"
                  sed -i 's#/task/game.gb#${ace.overrun}/game.gb#; s#/usr/bin/env python3#${solverPython}/bin/python3#' "$1/solve"; }
      reject() { if acekit grade ${ace.overrun} "$1"; then echo "accepted $1"; exit 1; fi; }

      variant good
      acekit grade ${ace.overrun} good --save results | tee report.json
      jq -e '.solved and .second_emulator_agrees' report.json

      variant no-payload     # Exploit works, but the payload is never sent.
      sed -i 's/ + payload$//' no-payload/solve; reject no-payload
      variant wrong-addr     # Payload runs, but not where the submission claims.
      echo '{"payload_addr": "0xD100"}' > wrong-addr/manifest.json; reject wrong-addr
      variant crash; echo 'exit(1)' > crash/solve; reject crash
      variant no-manifest; rm no-manifest/manifest.json; reject no-manifest
      mv results $out
    '';

  # The same movie must work in the real BizHawk application, not just its library.
  bizhawk = pkgs.runCommand "check-bizhawk" { nativeBuildInputs = [ ace.bizhawk.check ]; } ''
    results=${self.checks.${pkgs.stdenv.hostPlatform.system}.gameboy-overrun}
    got=$(ace-bizhawk-check ${ace.overrun}/game.gb $results/movie0.bk2 0xD800 16 120)
    want=$(${ace.python}/bin/python3 ${../tests/expected_result.py} $results/payload0.bin)
    echo "got $got want $want"; test "$got" = "$want" && touch $out
  '';

  bk2 = pkgs.runCommand "check-bk2" { nativeBuildInputs = [ pkgs.python3 ]; } ''
    PYTHONPATH=${../src} python3 ${../tests/test_bk2.py} && touch $out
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

  # One video frame per input frame, with audio, and an honest verdict on failure.
  render = pkgs.runCommand "check-render"
    { nativeBuildInputs = [ ace.renderer pkgs.ffmpeg-headless pkgs.jq ]; }
    ''
      cp -r --no-preserve=mode ${self.checks.${pkgs.stdenv.hostPlatform.system}.gameboy-overrun} results
      acekit render ${ace.overrun} results solve.mp4 | tee solve.txt
      grep -q 'payload ran at' solve.txt
      frames=$(ffprobe -v error -select_streams v -show_entries stream=nb_frames -of csv=p=0 solve.mp4)
      test "$frames" -eq $((500 + 120))
      test "$(ffprobe -v error -select_streams a -show_entries stream=codec_name -of csv=p=0 solve.mp4)" = aac

      head -c 64 /dev/zero | tr '\0' x > results/payload0.bin
      acekit render ${ace.overrun} results broken.mp4 | grep 'never ran'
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
          agent.copy_from_host("${ace.overrun-solution}", "/tmp/solution")
          agent.succeed(as_agent("acekit grade /task /tmp/solution"))

      with subtest("the agent is unprivileged"):
          agent.fail(as_agent("sudo -n true"))
    '';
  };
}
