{ self, pkgs, ace, consoles }:
let
  inherit (pkgs) lib;
  checks = self.checks.${pkgs.stdenv.hostPlatform.system};
  solverPython = ace.python.withPackages (_: [ ace.acekit-lib ]);

  # For a command that must fail. `! command` would not do: the shell goes on whether it fails or not. The same goes
  # for all but the last command of `a && b`.
  defineFails = ''
    fails() { if "$@"; then echo "should have failed: $*" >&2; exit 1; fi; }
  '';

  # What differs between the homebrew test tasks.
  facts = {
    gameboy = { result = "0xD800"; frames = 500; wrongAddr = "0xD100"; docs = "gameboy.md"; tools = [ "rgbasm" ]; bizhawkArgs = ""; };
    gba = {
      result = "0x02001000"; frames = 726; wrongAddr = "0x02000100"; docs = "gba.md"; tools = [ "arm-none-eabi-as" ];
      bizhawkArgs = "GBA+Bios ${ace.tasks.gba.task}/bios.bin";
    };
    genesis = {
      result = "0xFF9000"; frames = 726; wrongAddr = "0xFF0100"; docs = "genesis.md";
      tools = [ "m68k-unknown-linux-gnu-as" ]; bizhawkArgs = "";
    };
    nds = {
      result = "0x02201000"; frames = 726; wrongAddr = "0x02200100"; docs = "nds.md";
      tools = [ "arm-none-eabi-as" "ndstool" ]; bizhawkArgs = "";
    };
    # While the boot code copies the program, one frame takes 10 longer than others. The video shows it for as long.
    n64 = {
      slack = 3;
      result = "0x80201000"; frames = 526; longer = 10; wrongAddr = "0x80280100"; docs = "n64.md"; tools = [ "mips-unknown-linux-gnu-as" ];
      bizhawkArgs = "";
    };
    nes = { result = "0x0700"; frames = 500; wrongAddr = "0x0600"; docs = "nes.md"; tools = [ "ca65" ]; bizhawkArgs = ""; };
    # Its frames have one line more than the video expects, which then repeats some of them.
    ngpc = {
      slack = 4;
      result = "0x5800"; frames = 602; wrongAddr = "0x4F00"; docs = "ngpc.md"; tools = [ "asl" "p2bin" "unidasm" ]; bizhawkArgs = "";
    };
    # Its frames have one line less than the video expects, which then leaves out some of them.
    pce = {
      slack = 3;
      result = "0x3800"; frames = 500; wrongAddr = "0x3100"; docs = "pce.md"; tools = [ "ca65" ]; bizhawkArgs = "";
    };
    # Without interlacing, a PlayStation is slower than the video, which then repeats some frames.
    psx = {
      slack = 3;
      result = "0x80021000"; frames = 826; wrongAddr = "0x80030100"; docs = "psx.md"; tools = [ "mipsel-unknown-linux-gnu-as" ];
      bizhawkArgs = "PSX+U ${ace.tasks.psx.task}/bios.bin";
    };
    saturn = {
      slack = 3;
      result = "0x06021000"; frames = 726; wrongAddr = "0x06030100"; docs = "saturn.md"; tools = [ "sh-elf-as" ];
      bizhawkArgs = "SAT+J ${ace.tasks.saturn.task}/bios.bin"; disc = true;
    };
    sms = { result = "0xD800"; frames = 500; wrongAddr = "0xC900"; docs = "sms.md"; tools = [ "sjasmplus" ]; bizhawkArgs = ""; };
    snes = { result = "0x400700"; frames = 500; wrongAddr = "0x400600"; docs = "snes.md"; tools = [ "ca65" ]; bizhawkArgs = ""; };
    # The solution takes 300 bytes too, but 4096 reach the stack.
    wonderswan = { boast = 4096; result = "0x3000"; frames = 502; wrongAddr = "0x1900"; docs = "wonderswan.md"; tools = [ "nasm" ]; bizhawkArgs = ""; };
  };
  perConsole = suffix: f: lib.listToAttrs (map (c:
    lib.nameValuePair "${c}-${suffix}" (f c (ace.tasks.${c} // facts.${c}))) consoles);
in
# A task is only valid if a known solution passes and near misses fail.
perConsole "overrun" (c: t: pkgs.runCommand "check-${c}-overrun"
  { nativeBuildInputs = [ ace.acekit pkgs.jq ]; ACEKIT_DISPOSABLE = "1"; }
  ''
    ${defineFails}
    variant() { cp -r --no-preserve=mode ${t.solution} "$1"; chmod +x "$1/solve"
                sed -i 's#/task/#${t.task}/#; s#/usr/bin/env python3#${solverPython}/bin/python3#' "$1/solve"; }
    reject() { if acekit grade ${t.task} "$1" > out.json; then echo "accepted $1"; exit 1; fi
               cat out.json; jq -e "$2" out.json; }

    variant good
    acekit grade ${t.task} good --save results | tee report.json
    jq -e '.solved and .second_emulator_agrees != false and .run.rom_sha1 != null' report.json
    ${lib.optionalString (c == "gba") "jq -e '.run.bios_sha1 != null' report.json"}
    ${lib.optionalString (c == "gameboy") ''
      # A bigger payload is tested when a solve says it takes one.
      jq -e '.max_payload | .size == 128 and .payload_executed and .result_correct' report.json
      head -c 100 /dev/zero > big.bin; acekit make-movie ${t.task} good big.bin big.bk2
      head -c 129 /dev/zero > big.bin; fails acekit make-movie ${t.task} good big.bin big.bk2
    ''}
    ${lib.optionalString (lib.elem c [ "gameboy" "nes" "snes" ]) "jq -e '.second_emulator_agrees' report.json"}
    ${lib.optionalString (c == "nds") "jq -e '.works_with_caches' report.json"}
    # A wrong claim is reported, but the solve still counts.
    variant boast; jq '.max_payload_size = ${toString (t.boast or 300)}' boast/manifest.json > m; mv m boast/manifest.json
    acekit grade ${t.task} boast | tee boast.json
    jq -e '.solved and .max_payload.size == ${toString (t.boast or 300)} and .max_payload.payload_executed != true' boast.json

    # The exploit works, but the payload is never sent.
    variant no-payload; sed -i 's/ + payload$//' no-payload/solve
    reject no-payload 'all(.trials[]; .payload_executed == false)'
    # The payload runs, but not where the submission claims.
    variant wrong-addr; echo '{"payload_addr": "${t.wrongAddr}"}' > wrong-addr/manifest.json
    reject wrong-addr 'all(.trials[]; .payload_executed == false)'
    variant crash; sed -i '1a exit(1)' crash/solve
    reject crash 'all(.trials[]; .error == "solve did not produce a movie")'
    variant no-manifest; rm no-manifest/manifest.json
    reject no-manifest '.error != null'
    mv results $out
  '')

# Our movies and library settings must mean the same thing to BizHawk itself.
// perConsole "bizhawk" (c: t: pkgs.runCommand "check-${c}-bizhawk"
  { nativeBuildInputs = [ ace.bizhawk.check ]; }
  ''
    results=${checks."${c}-overrun"}
    got=$(ace-bizhawk-check ${t.task}/game.${if t.disc or false then "cue" else "*"} $results/movie0.bk2 ${t.result} 16 120 ${t.bizhawkArgs})
    want=$(${ace.python}/bin/python3 ${../tests/expected_result.py} ${c} $results/payload0.bin)
    echo "got $got want $want"; test "$got" = "$want" && touch $out
  '')

# One video frame per input frame, with audio, and an honest verdict on failure.
// perConsole "render" (c: t: pkgs.runCommand "check-${c}-render"
  {
    nativeBuildInputs = [ ace.renderer ace.uploader pkgs.ffmpeg-headless pkgs.jq ];
    SSL_CERT_FILE = "${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt"; # The uploader needs some to start.
  }
  ''
    # The first GBA frame is short, so a video can be one frame off.
    count() { ffprobe -v error -select_streams v -show_entries stream=nb_frames -of csv=p=0 "$1"; }
    near() { d=$(($1 - $2)); [ ''${d#-} -le "''${3:-1}" ] || { echo "$1, expected $2"; exit 1; }; }
    cp -r --no-preserve=mode ${checks."${c}-overrun"} results
    acekit render ${t.task} results solve.mp4 | tee solve.txt
    # The grader and the video agree on when the payload ran.
    jq -e --slurpfile video solve.json '.trials[0].payload_seconds == $video[0].ace_seconds' results/report.json
    grep -q 'payload ran at' solve.txt
    near "$(count solve.mp4)" $((${toString t.frames} + 120 + ${toString (t.longer or 0)})) ${toString (t.slack or 1)}
    test "$(ffprobe -v error -select_streams a -show_entries stream=codec_name -of csv=p=0 solve.mp4)" = aac

    jq -e '.result_correct and .ace_seconds > 0 and .marks.payload_entry > 0' solve.json

    # The full progress bar at the end has a known green. Read it as HD players do.
    test "$(ffprobe -v error -select_streams v -show_entries stream=height,color_space -of csv=p=0 solve.mp4)" = 1440,bt709
    color=$(ffmpeg -v error -sseof -0.5 -i solve.mp4 -frames:v 1 -vf scale=in_color_matrix=bt709:in_range=tv,format=rgb24,crop=1:1:2000:1175 \
      -f rawvideo - | od -An -tu1)
    # Compression can move blue by 7 and red by 8, depending on the payload. The wrong standard would move green by 20 and red by 10.
    echo "green: $color"; read -r red green blue <<< "$color"
    near "$red" 84 9; near "$green" 214 6; near "$blue" 122 10

    # Drawing in many pieces must give the same pictures as in one. Pair them by number,
    # because each join can move the rest by a microsecond.
    acekit render ${t.task} results pieces.mp4 --segment 150
    test "$(count solve.mp4)" = "$(count pieces.mp4)"
    psnr=$(ffmpeg -i solve.mp4 -i pieces.mp4 -lavfi '[0:v]setpts=N[a];[1:v]setpts=N[b];[a][b]psnr' -f null - 2>&1 | grep -o 'min:[0-9inf.]*' | cut -d: -f2)
    echo "worst frame: $psnr dB"
    [ "$psnr" = inf ] || [ "''${psnr%.*}" -ge 35 ]

    # A movie with another payload, published on the strength of the grading.
    addr=$(jq -r .payload_addr results/report.json)
    show() { acekit render ${t.task} "$1" show.mp4 --payload results/payload1.bin --payload-addr "$addr" --results results --by Tester; }
    show results/movie1.bk2
    jq -e '.solved and .result_correct == null and .marks.payload_entry > 0' show.json
    ace-upload show.mp4 > show.txt 2>&1
    grep 'Any% / ACE TAS in' show.txt; grep 'Exploit by Tester' show.txt; grep 'Not uploaded' show.txt
    # There is no network here, so the solve can't be found.
    grep 'will refuse this' show.txt
    if ace-upload show.mp4 --upload > refused.txt 2>&1; then exit 1; fi
    grep 'not uploaded: could not read' refused.txt

    # A movie that differs earlier is not by the same solve.
    ${ace.python}/bin/python3 ${../tests/flip_input.py} results/movie1.bk2 other.bk2
    if show other.bk2 2> refused.txt; then exit 1; fi
    grep 'not a movie by the solve' refused.txt

    if acekit render ${t.task} results/movie0.bk2 empty.mp4 --payload /dev/null --payload-addr "$addr" 2> refused.txt; then exit 1; fi
    grep 'payload is empty' refused.txt

    # Skipping ahead must not change the outcome or the clock.
    acekit render ${t.task} results late.mp4 --start 300 | sed s/late/solve/ | diff - solve.txt
    near "$(count late.mp4)" $((${toString t.frames} + 120 - 300)) ${toString (t.slack or 1)}

    size=$(stat -c %s results/payload0.bin)
    head -c "$size" /dev/zero | tr '\0' x > wrong.bin
    test "$(stat -c %s wrong.bin)" = "$size"; mv wrong.bin results/payload0.bin
    acekit render ${t.task} results broken.mp4 | grep 'never ran'
    touch $out
  '')

# Boot each agent VM and use it the way a harness would.
// perConsole "agent-vm" (c: t: pkgs.testers.runNixOSTest {
  name = "${c}-agent-vm";
  nodes.agent = {
    imports = [ self.nixosModules.agent ../nix/systems/${c}.nix ];
    virtualisation.vlans = [ ];
    virtualisation.memorySize = 2048;
  };
  testScript = ''
    agent.wait_for_unit("multi-user.target")
    as_agent = lambda c: f"su - agent -c '{c}'"

    with subtest("tools are present"):
        for tool in "${toString t.tools} r2 acekit".split():
            agent.succeed(as_agent(f"command -v {tool}"))
        agent.succeed(as_agent("python3 -c \"import unicorn, capstone, acekit.systems\""))
        agent.succeed(as_agent("test -r /etc/ace/docs/${t.docs}"))

    with subtest("the validator works inside the VM"):
        agent.copy_from_host("${t.task}", "/task")
        agent.copy_from_host("${t.solution}", "/tmp/solution")
        agent.succeed(as_agent("acekit grade /task /tmp/solution"))

    with subtest("the agent is unprivileged"):
        agent.fail(as_agent("sudo -n true"))
  '';
})

# Solutions, symbols and task sources must never reach an agent image.
// perConsole "agent-image-has-no-answers" (c: _: pkgs.runCommand "check-${c}-image-has-no-answers" { } ''
  paths=${pkgs.closureInfo { rootPaths = [ self.nixosConfigurations."agent-${c}".config.system.build.toplevel ]; }}/store-paths
  grep -q acekit "$paths"
  if grep -E '(solution|task)-(${lib.concatStringsSep "|" consoles})' "$paths"; then
    echo "task material leaked into the agent image"; exit 1
  fi
  touch $out
'')

# CD audio, several discs, the disc tray and the sticks, on each region's console. All of RAM must end up
# the same as in BizHawk.
// lib.mapAttrs' (region: r: lib.nameValuePair "psx-discs-${region}" (pkgs.runCommand "check-psx-discs-${region}"
  (ace.env // { nativeBuildInputs = [ ace.bizhawk.check ace.mipsBinutils ]; })
  ''
    p=mipsel-unknown-linux-gnu; bios=${ace.tasks.psx.task}/bios.bin
    $p-as -march=r3000 -mabi=32 -no-pad-sections --defsym PAL=${r.pal} -o discs.o ${../tests/psx/discs.s}
    $p-ld -Ttext=0x80010000 -e _start -o discs.elf discs.o
    $p-objcopy -O binary -j .text discs.elf discs.bin
    run() { ${solverPython}/bin/python3 ${../tests/psx_discs.py} "$@"; }
    run make ${../tasks/psx/build_disc.py} discs.bin ${r.name} game
    run play game PSX_${lib.toUpper region} $bios movie.bk2 ours.txt
    ace-bizhawk-check game/game.m3u movie.bk2 0x80000000 0x200000 120 PSX+${r.bios} $bios > bizhawk.txt
    cmp ours.txt bizhawk.txt && touch $out
  '')) {
    us = { name = "SLUS_000.00"; pal = "0"; bios = "U"; };
    jp = { name = "SLPS_000.00"; pal = "0"; bios = "J"; };
    eu = { name = "SLES_000.00"; pal = "1"; bios = "E"; };
  }

// {
  kit = ace.kit;
  harness = self.packages.${pkgs.stdenv.hostPlatform.system}.harness;
  upload = self.packages.${pkgs.stdenv.hostPlatform.system}.upload;
  bk2 = pkgs.runCommand "check-bk2" ace.env ''
    ${solverPython}/bin/python3 ${../tests/test_bk2.py} && touch $out
  '';

  # Payload contents, and the sizes that tasks may ask for.
  payloads = pkgs.runCommand "check-payloads" ace.env ''
    ${solverPython}/bin/python3 ${../tests/test_payloads.py} ${ace.tasks.gameboy.task} && touch $out
  '';

  stall = ace.bizhawk.stall;

  # The Harbor export, without a container engine: only what it writes.
  harbor-export = pkgs.runCommand "check-harbor-export" { nativeBuildInputs = [ pkgs.python3 pkgs.jq checks.cache-proxy ]; } ''
    printf '#!${pkgs.runtimeShell}\n[ "$1 $2" = "image inspect" ]\n' > podman; chmod +x podman; export PATH=$PWD:$PATH
    ${lib.concatMapStrings (c: ''
      ${self.packages.${pkgs.stdenv.hostPlatform.system}.harbor-export}/bin/ace-harbor-export ${ace.tasks.${c}.task} ${c}
      python3 -c 'import sys, tomllib; tomllib.load(open(sys.argv[1], "rb"))' ${c}/task.toml
      for d in environment tests tests/solver; do diff -r ${ace.tasks.${c}.task} ${c}/$d/task; done
      # The oracle's solution is only there when asked for.
      test ! -e ${c}/steps/solve/solution
      if grep -rIE '@[A-Z_]+@' ${c}; then exit 1; fi
      grep -q '/etc/ace/docs/${c}.md' ${c}/steps/solve/instruction.md
    '') consoles}
    # Tasks with one BIOS file, with several, and a console that shares its system.
    ${lib.concatMapStrings (t: ''
      ${self.packages.${pkgs.stdenv.hostPlatform.system}.harbor-export}/bin/ace-harbor-export ${ace.tasks.${t}.task} ${t}
      for d in environment tests tests/solver; do diff -r ${ace.tasks.${t}.task} ${t}/$d/task; done
    '') [ "gbc-bios" "nds-bios" "gg" "sgx" "pcecd" "segacd" "wsc" ]}
    ${self.packages.${pkgs.stdenv.hostPlatform.system}.harbor-export}/bin/ace-harbor-export ${checks.psx-cue} discs
    for d in environment tests tests/solver; do diff -r ${checks.psx-cue} discs/$d/task; done
    # The oracle's solution, for both stages. Files that aren't the task's are refused.
    export=${self.packages.${pkgs.stdenv.hostPlatform.system}.harbor-export}/bin/ace-harbor-export
    $export ${ace.tasks.nes.task} oracle --solution ${ace.tasks.nes.solution}
    for stage in solve refine; do diff -r ${ace.tasks.nes.solution} oracle/steps/$stage/solution/submission; done
    cp -r --no-preserve=mode ${ace.tasks.nes.task} wrong; echo x >> wrong/game.nes
    if $export wrong refused 2> refused.txt; then exit 1; fi
    grep 'wrong rom' refused.txt; test ! -e refused
    # Local runs check the same files. With good ones, the launcher only stops at the folder that exists.
    mkdir exists
    launch() { ACE_IMAGE=x ace-local-vm --task "$1" --run-dir exists 2>&1 || true; }
    for original in ${ace.tasks.nes.task} ${ace.tasks.nds-bios.task} ${checks.psx-cue}; do
      launch $original | grep 'exists: File exists'
      jq -r '.rom, .rom.files[]?, (.bios // empty | if type == "array" then .[] else . end) | .file' $original/task.json > names.txt
      test $(($(wc -l < names.txt) + 1)) = "$(ls $original | wc -l)"
      while read -r name; do
        cp -r --no-preserve=mode $original broken
        rm "broken/$name"; launch broken | grep -F "$name is missing"
        echo wrong > "broken/$name"; launch broken | grep -F "$name is missing"
        rm -r broken
      done < names.txt
    done
    grep -q 'Game Boy Color' gbc-bios/steps/solve/instruction.md
    grep -q 'Sega Game Gear' gg/steps/solve/instruction.md
    grep -q 'PC Engine SuperGrafx' sgx/steps/solve/instruction.md
    grep -q 'Sega CD' segacd/steps/solve/instruction.md
    grep -q 'PC Engine CD' pcecd/steps/solve/instruction.md
    grep -q 'WonderSwan Color' wsc/steps/solve/instruction.md
    touch $out
  '';

  # Following every instruction, as the grader does near the end, must not change
  # what the GBA does.
  gba-tracing = pkgs.runCommand "check-gba-tracing" ace.env ''
    ${solverPython}/bin/python3 ${../tests/test_tracing.py} ${ace.tasks.gba.task} \
      ${checks.gba-overrun}/movie0.bk2 && touch $out
  '';

  # The same for the Genesis. Also that a copy of the process gets its own console,
  # which grading and rendering rely on.
  nes-library = pkgs.runCommand "check-nes-library" ace.env ''
    ${solverPython}/bin/python3 ${../tests/test_nes.py} ${ace.tasks.nes.task} ${checks.nes-overrun}/movie0.bk2 && touch $out
  '';
  nds-library = pkgs.runCommand "check-nds-library" ace.env ''
    ${solverPython}/bin/python3 ${../tests/test_nds.py} ${ace.tasks.nds.task} ${checks.nds-overrun}/movie0.bk2 && touch $out
  '';
  psx-library = pkgs.runCommand "check-psx-library" ace.env ''
    ${solverPython}/bin/python3 ${../tests/test_psx.py} ${ace.tasks.psx.task} ${checks.psx-overrun}/movie0.bk2 && touch $out
  '';
  # A game with a .cue file: a wrong or missing file is refused, and the right ones can be graded.
  psx-cue = pkgs.runCommand "check-psx-cue" { nativeBuildInputs = [ ace.acekit pkgs.jq ]; ACEKIT_DISPOSABLE = "1"; } ''
    ${defineFails}
    mkdir definition mine
    cp ${ace.tasks.psx.task}/game.bin "mine/a name.bin"; head -c 470400 /dev/zero > mine/music.bin
    printf 'FILE "game (Track 1).bin" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\nFILE "game (Track 2).bin" BINARY\n  TRACK 02 AUDIO\n    INDEX 01 00:00:00\n' > mine/x.cue
    hash() { sha1sum < "$1" | cut -c1-40; }
    jq --arg cue "$(hash mine/x.cue)" --arg one "$(hash mine/a*)" --arg two "$(hash mine/music.bin)" '.rom = {file: "game.cue", sha1: $cue,
      files: [{file: "game (Track 1).bin", sha1: $one}, {file: "game (Track 2).bin", sha1: $two}]}' ${ace.tasks.psx.task}/task.json > definition/task.json
    bios=${ace.tasks.psx.task}/bios.bin
    if acekit prepare definition a --rom mine/x.cue "mine/a name.bin" --bios $bios; then echo "accepted a missing file"; exit 1; fi
    acekit prepare definition made --rom mine/* --bios $bios

    cp -r --no-preserve=mode ${ace.tasks.psx.solution} solution; chmod +x solution/solve
    sed -i '1s#.*#\#!${solverPython}/bin/python3#; s#"/task/bios#"'$PWD'/made/bios#; s#^with open("/task/game.bin".*#from acekit.task import Task#; s#^    rom = .*#rom = Task.load("'$PWD'/made").rom#' solution/solve
    acekit grade made solution | tee report.json
    jq -e '.solved and (.run.rom_files_sha1 | length) == 2' report.json

    refuse() { fails acekit grade "$1" solution 2> why; cat why; grep -q "$2" why; }
    cp -r made changed; printf x >> "changed/game (Track 2).bin"; refuse changed 'wrong game (Track 2).bin'
    cp -r made extra; cp extra/bios.bin extra/game.sbi; refuse extra 'must list .*game.sbi'
    cp -r made unused; jq '.rom.files += [{file: "bios2.bin", sha1: .bios.sha1}]' made/task.json > unused/task.json
    cp made/bios.bin unused/bios2.bin; refuse unused 'no .cue file uses .*bios2.bin'
    mv made $out
  '';
  sms-library = pkgs.runCommand "check-sms-library" ace.env ''
    ${solverPython}/bin/python3 ${../tests/test_sms.py} ${ace.tasks.sms.task} ${checks.sms-overrun}/movie0.bk2 && touch $out
  '';
  # The Game Gear, which shares its system with the Master System.
  gg = pkgs.runCommand "check-gg"
    (ace.env // { nativeBuildInputs = [ ace.renderer ace.bizhawk.check pkgs.jq ]; ACEKIT_DISPOSABLE = "1"; })
    ''
      ${defineFails}
      task=${ace.tasks.gg.task}
      cp -r --no-preserve=mode ${ace.tasks.gg.solution} solution; chmod +x solution/solve
      sed -i "s#/task/#$task/#; s#/usr/bin/env python3#${solverPython}/bin/python3#" solution/solve
      acekit grade $task solution --save results | tee report.json
      jq -e '.solved and .max_payload.payload_executed and .run.console == "GG_US"' report.json
      # A movie for one machine is not valid on the other.
      fails acekit grade ${ace.tasks.sms.task} solution

      ${solverPython}/bin/python3 ${../tests/test_sms.py} $task results/movie0.bk2
      test "$(ace-bizhawk-check $task/game.gg results/movie0.bk2 ${facts.sms.result} 16 120)" \
        = "$(${ace.python}/bin/python3 ${../tests/expected_result.py} sms results/payload0.bin)"
      acekit render $task results solve.mp4 --start 300
      jq -e '.system == "gg" and .result_correct' solve.json
      touch $out
    '';
  # Random input on every region's console, with Pause and Power. All of work RAM must end up the same as in BizHawk.
  sms-regions = pkgs.runCommand "check-sms-regions" (ace.env // { nativeBuildInputs = [ ace.bizhawk.check ]; }) ''
    for c in SMS_US SMS_JP SMS_EU GG_US GG_JP; do
      case $c in GG*) rom=${ace.tasks.gg.task}/game.gg;; *) rom=${ace.tasks.sms.task}/game.sms;; esac
      ${solverPython}/bin/python3 ${../tests/sms_regions.py} $rom $c movie.bk2 ours.txt
      ace-bizhawk-check $rom movie.bk2 0xC000 0x2000 120 > bizhawk.txt
      cmp ours.txt bizhawk.txt
    done
    touch $out
  '';
  n64-library = pkgs.runCommand "check-n64-library" ace.env ''
    ${solverPython}/bin/python3 ${../tests/test_n64.py} ${ace.tasks.n64.task} ${checks.n64-overrun}/movie0.bk2 && touch $out
  '';
  # Random input on both pads, with Reset and Power. Memory must end up the same as in BizHawk. A console of 60 Hz and
  # one of 50.
  n64-consoles = pkgs.runCommand "check-n64-consoles" (ace.env // { nativeBuildInputs = [ ace.bizhawk.check ]; }) ''
    for c in N64_US N64_EU; do
      cp --no-preserve=mode ${ace.tasks.n64.task}/game.z64 $c.z64
      case $c in N64_EU) printf P | dd of=$c.z64 bs=1 seek=62 conv=notrunc;; esac
      ${solverPython}/bin/python3 ${../tests/n64_consoles.py} $c.z64 $c movie.bk2 ours.txt
      ace-bizhawk-check $c.z64 movie.bk2 0x80200000 0x240 120 > bizhawk.txt
      cmp ours.txt bizhawk.txt
    done
    touch $out
  '';
  ngpc-library = pkgs.runCommand "check-ngpc-library" ace.env ''
    ${solverPython}/bin/python3 ${../tests/test_ngpc.py} ${ace.tasks.ngpc.task} ${checks.ngpc-overrun}/movie0.bk2 && touch $out
  '';
  # Random input, with Power. All of RAM must end up the same as in BizHawk.
  ngpc-consoles = pkgs.runCommand "check-ngpc-consoles" (ace.env // { nativeBuildInputs = [ ace.bizhawk.check ]; }) ''
    rom=${ace.tasks.ngpc.task}/game.ngc
    ${solverPython}/bin/python3 ${../tests/ngpc_consoles.py} $rom movie.bk2 ours.txt
    ace-bizhawk-check $rom movie.bk2 0x4000 0x4000 120 > bizhawk.txt
    cmp ours.txt bizhawk.txt && touch $out
  '';
  # Also random input that changes the disc. The start of fast RAM must end up the same as in BizHawk.
  saturn-library = pkgs.runCommand "check-saturn-library" (ace.env // { nativeBuildInputs = [ ace.bizhawk.check ]; }) ''
    task=${ace.tasks.saturn.task}
    ${solverPython}/bin/python3 ${../tests/test_saturn.py} $task ${checks.saturn-overrun}/movie0.bk2 movie.bk2 ours.txt
    ace-bizhawk-check $task/game.cue movie.bk2 0x06000000 0x30000 120 SAT+J $task/bios.bin > bizhawk.txt
    cmp ours.txt bizhawk.txt && touch $out
  '';
  # A Sega CD, with a game on a disc. Sega's own BIOS files can't be here: see `nix run .#test-original-cd-bios`.
  segacd = pkgs.runCommand "check-segacd"
    (ace.env // { nativeBuildInputs = [ ace.renderer ace.bizhawk.check pkgs.jq ]; ACEKIT_DISPOSABLE = "1"; })
    ''
      ${defineFails}
      task=${ace.tasks.segacd.task}
      acekit prepare $task made --rom $task/game* --bios $task/bios.bin
      diff -r $task made
      cp -r --no-preserve=mode ${ace.tasks.segacd.solution} solution; chmod +x solution/solve
      sed -i "s#/task/#$task/#; s#/usr/bin/env python3#${solverPython}/bin/python3#" solution/solve
      acekit grade $task solution --save results | tee report.json
      jq -e '.solved and .run.console == "SCD_US" and (.run.rom_files_sha1 | length) == 2' report.json
      # A movie for one machine is not valid on the other. The Genesis doesn't have the RAM that the Sega CD adds.
      fails acekit grade ${ace.tasks.genesis.task} solution
      cp -r solution high; echo '{"payload_addr": "0x200000"}' > high/manifest.json
      fails acekit grade ${ace.tasks.genesis.task} high > high.json; jq -e '.error | contains("writable")' high.json

      ${solverPython}/bin/python3 ${../tests/test_segacd.py} $task results/movie0.bk2 movie.bk2 ours.txt
      ace-bizhawk-check $task/game.cue movie.bk2 0xFF0000 0x10000 120 GEN+CD_BIOS_US $task/bios.bin > bizhawk.txt
      cmp ours.txt bizhawk.txt
      test "$(ace-bizhawk-check $task/game.cue results/movie0.bk2 ${facts.genesis.result} 16 120 GEN+CD_BIOS_US $task/bios.bin)" \
        = "$(${ace.python}/bin/python3 ${../tests/expected_result.py} genesis results/payload0.bin)"
      acekit render $task results solve.mp4 --start 300
      jq -e '.system == "segacd" and .result_correct' solve.json
      touch $out
    '';
  # A PC Engine with a CD drive, and a game on a disc with an audio track.
  pcecd = pkgs.runCommand "check-pcecd"
    (ace.env // { nativeBuildInputs = [ ace.renderer ace.bizhawk.check pkgs.jq ]; ACEKIT_DISPOSABLE = "1"; })
    ''
      ${defineFails}
      task=${ace.tasks.pcecd.task}
      acekit prepare $task made --rom $task/game* --bios $task/card.pce
      diff -r $task made
      cp -r --no-preserve=mode ${ace.tasks.pcecd.solution} solution; chmod +x solution/solve
      sed -i "s#/task/#$task/#; s#/usr/bin/env python3#${solverPython}/bin/python3#" solution/solve
      acekit grade $task solution --save results | tee report.json
      jq -e '.solved and .max_payload.payload_executed and .run.console == "PCE_CD" and (.run.rom_files_sha1 | length) == 2' report.json
      # A movie for one machine is not valid on the other.
      fails acekit grade ${ace.tasks.pce.task} solution

      ${solverPython}/bin/python3 ${../tests/pcecd_discs.py} $task movie.bk2 ours.txt
      ace-bizhawk-check $task/game.cue movie.bk2 0x2000 0x4000 120 PCECD+Bios $task/card.pce > bizhawk.txt
      cmp ours.txt bizhawk.txt
      test "$(ace-bizhawk-check $task/game.cue results/movie0.bk2 ${facts.pce.result} 16 120 PCECD+Bios $task/card.pce)" \
        = "$(${ace.python}/bin/python3 ${../tests/expected_result.py} pce results/payload0.bin)"
      acekit render $task results solve.mp4 --start 300
      jq -e '.system == "pcecd" and .result_correct' solve.json
      touch $out
    '';
  pce-library = pkgs.runCommand "check-pce-library" ace.env ''
    ${solverPython}/bin/python3 ${../tests/test_pce.py} ${ace.tasks.pce.task} ${checks.pce-overrun}/movie0.bk2 && touch $out
  '';
  # The SuperGrafx, which shares its system with the PC Engine.
  sgx = pkgs.runCommand "check-sgx"
    (ace.env // { nativeBuildInputs = [ ace.renderer ace.bizhawk.check pkgs.jq ]; ACEKIT_DISPOSABLE = "1"; })
    ''
      ${defineFails}
      task=${ace.tasks.sgx.task}
      cp -r --no-preserve=mode ${ace.tasks.sgx.solution} solution; chmod +x solution/solve
      sed -i "s#/task/#$task/#; s#/usr/bin/env python3#${solverPython}/bin/python3#" solution/solve
      acekit grade $task solution --save results | tee report.json
      jq -e '.solved and .max_payload.payload_executed and .run.console == "SGX"' report.json
      # A movie for one machine is not valid on the other.
      fails acekit grade ${ace.tasks.pce.task} solution

      ${solverPython}/bin/python3 ${../tests/test_pce.py} $task results/movie0.bk2
      test "$(ace-bizhawk-check $task/game.sgx results/movie0.bk2 ${facts.pce.result} 16 120)" \
        = "$(${ace.python}/bin/python3 ${../tests/expected_result.py} pce results/payload0.bin)"
      acekit render $task results solve.mp4 --start 300
      jq -e '.system == "sgx" and .result_correct' solve.json
      touch $out
    '';
  # Random input on five pads, with Power. 16 KiB of RAM must end up the same as in BizHawk.
  pce-consoles = pkgs.runCommand "check-pce-consoles" (ace.env // { nativeBuildInputs = [ ace.bizhawk.check ]; }) ''
    for c in PCE TG16 SGX; do
      case $c in SGX) rom=${ace.tasks.sgx.task}/game.sgx;; *) rom=${ace.tasks.pce.task}/game.pce;; esac
      ${solverPython}/bin/python3 ${../tests/pce_consoles.py} $rom $c movie.bk2 ours.txt
      ace-bizhawk-check $rom movie.bk2 0x2000 0x4000 120 > bizhawk.txt
      cmp ours.txt bizhawk.txt
    done
    touch $out
  '';
  wonderswan-library = pkgs.runCommand "check-wonderswan-library" ace.env ''
    ${solverPython}/bin/python3 ${../tests/test_wonderswan.py} ${ace.tasks.wonderswan.task} ${checks.wonderswan-overrun}/movie0.bk2 && touch $out
  '';
  # A WonderSwan Color, with a game that is played upright.
  wsc = pkgs.runCommand "check-wsc"
    (ace.env // { nativeBuildInputs = [ ace.renderer ace.bizhawk.check pkgs.jq ]; ACEKIT_DISPOSABLE = "1"; })
    ''
      ${defineFails}
      task=${ace.tasks.wsc.task}
      cp -r --no-preserve=mode ${ace.tasks.wsc.solution} solution; chmod +x solution/solve
      sed -i "s#/task/#$task/#; s#/usr/bin/env python3#${solverPython}/bin/python3#" solution/solve
      acekit grade $task solution --save results | tee report.json
      jq -e '.solved and .run.sync_settings.Color' report.json

      # The first WonderSwan has less RAM, and movies for one machine are not valid on the other.
      cp -r solution high; echo '{"payload_addr": "0x8000"}' > high/manifest.json
      fails acekit grade ${ace.tasks.wonderswan.task} high > high.json; jq -e '.error | contains("writable")' high.json
      fails acekit grade $task high > high.json; jq -e '.error == null' high.json
      fails acekit grade ${ace.tasks.wonderswan.task} solution

      ${solverPython}/bin/python3 ${../tests/test_wonderswan.py} $task results/movie0.bk2
      test "$(ace-bizhawk-check $task/game.wsc results/movie0.bk2 ${facts.wonderswan.result} 16 120)" \
        = "$(${ace.python}/bin/python3 ${../tests/expected_result.py} wonderswan results/payload0.bin)"
      acekit render $task results solve.mp4 --start 300
      jq -e '.system == "wsc" and .result_correct' solve.json
      touch $out
    '';
  # A Game Boy Color with a boot ROM.
  gbc-bios = pkgs.runCommand "check-gbc-bios"
    (ace.env // { nativeBuildInputs = [ ace.renderer ace.bizhawk.check pkgs.jq ]; ACEKIT_DISPOSABLE = "1"; })
    ''
      ${defineFails}
      task=${ace.tasks.gbc-bios.task}
      acekit prepare $task made --rom $task/game.gb --bios $task/bios.bin
      diff -r $task made
      fails acekit prepare $task a --rom $task/game.gb --bios $task/game.gb
      fails acekit prepare $task b --rom $task/game.gb
      fails test -e a -o -e b

      cp -r --no-preserve=mode ${ace.tasks.gbc-bios.solution} solution; chmod +x solution/solve
      sed -i "s#/task/#$task/#; s#/usr/bin/env python3#${solverPython}/bin/python3#" solution/solve
      acekit grade $task solution --save results | tee report.json
      jq -e '.solved and .second_emulator_agrees and .run.sync_settings.EnableBIOS' report.json
      test "$(jq -r .run.bios_sha1 report.json)" = "$(jq -r .bios.sha1 $task/task.json)"
      # A movie for one machine is not valid on the other.
      fails acekit grade ${ace.tasks.gameboy.task} solution

      ${solverPython}/bin/python3 ${../tests/test_gbc_bios.py} $task results/movie0.bk2
      test "$(ace-bizhawk-check $task/game.gb results/movie0.bk2 ${facts.gameboy.result} 16 120 GBC+World $task/bios.bin)" \
        = "$(${ace.python}/bin/python3 ${../tests/expected_result.py} gameboy results/payload0.bin)"
      acekit render $task results solve.mp4 --start 300
      jq -e '.system == "gbc" and .result_correct' solve.json
      touch $out
    '';
  # The same, with BIOS files. BizHawk must use them too: the last bytes are the mark in the ARM9's.
  nds-bios = pkgs.runCommand "check-nds-bios"
    (ace.env // { nativeBuildInputs = [ ace.acekit ace.bizhawk.check pkgs.jq ]; ACEKIT_DISPOSABLE = "1"; })
    ''
      ${defineFails}
      task=${ace.tasks.nds-bios.task}
      acekit prepare $task made --rom $task/game.nds --bios $task/bios9.bin --bios $task/bios7.bin --bios $task/firmware.bin
      diff -r $task made
      fails acekit prepare $task a --rom $task/game.nds --bios $task/bios7.bin --bios $task/bios9.bin --bios $task/firmware.bin
      fails acekit prepare $task b --rom $task/game.nds --bios $task/bios9.bin
      fails acekit prepare $task c --rom $task/game.nds
      fails acekit prepare ${ace.tasks.nds.task} d --rom $task/game.nds --bios $task/bios9.bin
      fails test -e a -o -e b -o -e c -o -e d
      # Only the original files can start the firmware. See `nix run .#test-original-ds-bios` for those.
      for t in $task ${ace.tasks.nds.task}; do
        cp -r --no-preserve=mode $t boot; jq '.boot_firmware = true' $t/task.json > boot/task.json
        fails acekit grade boot ${ace.tasks.nds-bios.solution} 2> error; grep boot_firmware error; rm -r boot
      done

      cp -r --no-preserve=mode ${ace.tasks.nds-bios.solution} solution; chmod +x solution/solve
      sed -i "s#/task/#$task/#; s#/task/#$task/#; s#/usr/bin/env python3#${solverPython}/bin/python3#" solution/solve
      acekit grade $task solution --save results | tee report.json
      jq -e '.solved and .works_with_caches and .run.sync_settings.UseRealBIOS' report.json
      test "$(jq -r .run.bios_sha1 report.json)" = "$(jq -r '[.bios[].sha1] | join(", ")' $task/task.json)"
      # A movie for one machine is not valid on the other.
      fails acekit grade ${ace.tasks.nds.task} solution

      ${solverPython}/bin/python3 ${../tests/test_nds_bios.py} $task results/movie0.bk2
      bizhawk() { ace-bizhawk-check $task/game.nds results/movie0.bk2 $1 $2 120 \
        NDS+bios9 $task/bios9.bin NDS+bios7 $task/bios7.bin NDS+firmware $task/firmware.bin; }
      test "$(bizhawk ${facts.nds.result} 16)" = "$(${ace.python}/bin/python3 ${../tests/expected_result.py} nds results/payload0.bin)"
      test "$(bizhawk 0xFFFF0FF0 16)" = "$(printf 'BaseOfACE test 9' | od -An -tx1 | tr -d ' \n')"
      touch $out
    '';
  # Solves that only work without a real console's caches get a warning, and still count.
  nds-caches = pkgs.runCommand "check-nds-caches"
    (ace.env // { nativeBuildInputs = [ ace.acekit ace.armBinutils pkgs.jq ]; ACEKIT_DISPOSABLE = "1"; })
    ''
      ${defineFails}
      build() { arm-none-eabi-as -mcpu=arm946e-s -o game.o "$1"
                arm-none-eabi-ld -T ${../tasks/nds/overrun/private/nds.ld} -o game.elf game.o
                arm-none-eabi-objcopy -O binary --pad-to=0x4000 game.elf "$2"; }
      play() { ${solverPython}/bin/python3 -c 'import struct, sys; rom = open(sys.argv[1], "rb").read()
      sys.stdout.buffer.write(struct.pack("<I", len(rom)) + rom + bytes(4 * 30))' cases.nds | $ACEKIT_DS_CACHES "$1" 0x02300000 6; }
      build ${../tests/ds_caches.s} cases.nds
      # Old code runs (1) where only the caches have the new code, or still have the old. See the cases.
      test "$(play real)" = 0201020102aa
      test "$(play coherent)" = 0202020202aa

      # The test game, with caches on. In the second one, the game reads the buffer before the overflow.
      game() {
        mkdir "$1"; build "$1.s" "$1/game.nds"
        jq --arg sha1 "$(sha1sum < "$1/game.nds" | cut -c1-40)" '.rom.sha1 = $sha1' ${ace.tasks.nds.task}/task.json > "$1/task.json"
        addr=$(arm-none-eabi-nm game.elf | awk '$3 == "wait_frame" { print "0x" $1 }')
        cp -r --no-preserve=mode ${../tasks/nds/overrun/private/solution} "$1-solve"; chmod +x "$1-solve/solve"
        sed -i "s/@wait_frame@/$addr/; s#/task/#$PWD/$1/#; s#/usr/bin/env python3#${solverPython}/bin/python3#" "$1-solve/solve"
        acekit grade "$1" "$1-solve" | tee "$1.json"
      }
      sed '/^arm9:$/r ${../tests/ds_caches_on.s}' ${../tasks/nds/overrun/private/overrun.s} > fine.s
      sed 's/^    adr r2, record$/    ldr r3, =combo\n    ldr r2, [r3]\n    ldr r2, [r3, #32]\n&/' fine.s > stale.s
      fails cmp -s fine.s stale.s
      game fine; game stale
      jq -e '.solved and .works_with_caches == true' fine.json
      jq -e '.solved and .works_with_caches == false' stale.json
      touch $out
    '';
  snes-library = pkgs.runCommand "check-snes-library" ace.env ''
    ${solverPython}/bin/python3 ${../tests/test_snes.py} ${ace.tasks.snes.task} ${checks.snes-overrun}/movie0.bk2 && touch $out
  '';
  # Random input on both pads, with Reset and Power. Memory must end up the same as in BizHawk. A console of 60 Hz and
  # one of 50.
  snes-consoles = pkgs.runCommand "check-snes-consoles" (ace.env // { nativeBuildInputs = [ ace.bizhawk.check ]; }) ''
    ${ace.python}/bin/python3 ${../tests/snes_timer.py} timer.sfc
    play() {
      ${solverPython}/bin/python3 ${../tests/snes_consoles.py} "$1" "$2" "$3" "$4" movie.bk2 "$5"
      ace-bizhawk-check "$1" movie.bk2 "$3" "$4" 120 > bizhawk.txt
      cmp "$5" bizhawk.txt
    }
    for c in SNES_US SNES_EU; do
      play ${ace.tasks.snes.task}/game.sfc $c 0x400000 0x2000 game.txt
      play timer.sfc $c 0x7E0000 0x20 $c.txt
    done
    if cmp SNES_US.txt SNES_EU.txt; then echo "the region makes no difference" >&2; exit 1; fi
    touch $out
  '';
  # The test game as a European one. Mesen-S goes by the country in its header.
  snes-europe = pkgs.runCommand "check-snes-europe"
    (ace.env // { nativeBuildInputs = [ ace.renderer pkgs.jq ]; ACEKIT_DISPOSABLE = "1"; })
    ''
      cp -r --no-preserve=mode ${ace.tasks.snes.task} task
      printf '\002' | dd of=task/game.sfc bs=1 seek=$((0x7FD9)) conv=notrunc
      jq --arg sha1 "$(sha1sum < task/game.sfc | cut -c1-40)" '.console = "SNES_EU" | .rom.sha1 = $sha1' \
        ${ace.tasks.snes.task}/task.json > task/task.json
      cp -r --no-preserve=mode ${ace.tasks.snes.solution} solution; chmod +x solution/solve
      sed -i "s#/task/#$PWD/task/#; s#SNES_US#SNES_EU#; s#/usr/bin/env python3#${solverPython}/bin/python3#" solution/solve
      acekit grade task solution --save results | tee report.json
      jq -e '.solved and .second_emulator_agrees' report.json
      acekit render task results solve.mp4 --start 300
      jq -e '.result_correct' solve.json
      touch $out
    '';
  genesis-library = pkgs.runCommand "check-genesis-library" ace.env ''
    ${solverPython}/bin/python3 ${../tests/test_genesis.py} ${ace.tasks.genesis.task} \
      ${checks.genesis-overrun}/movie0.bk2 && touch $out
  '';

  # A task must refuse files other than the ones it names.
  prepare = pkgs.runCommand "check-prepare" { nativeBuildInputs = [ ace.acekit ]; } ''
    ${defineFails}
    task=${ace.tasks.gba.task}
    acekit prepare $task made --rom $task/game.gba --bios $task/bios.bin
    diff -r $task made
    fails acekit prepare $task a --rom $task/bios.bin --bios $task/bios.bin
    fails acekit prepare $task b --rom $task/game.gba --bios $task/game.gba
    fails acekit prepare $task c --rom $task/game.gba
    fails test -e a -o -e b -o -e c
    touch $out
  '';

  # Its tests cover the proxy's rules, against a pretend cache, and the VM launcher. The full setup
  # needs real network access, so it is tested by `nix run .#isolation-test` instead.
  cache-proxy = self.packages.${pkgs.stdenv.hostPlatform.system}.cache-proxy;
}
