{ pkgs }:
let
  inherit (pkgs) lib;
  python = pkgs.python3;

  bizhawk = import ./bizhawk.nix { inherit pkgs; };

  gbshim = pkgs.runCommandCC "acekit-gbshim" { } ''
    mkdir -p $out/lib
    $CC -O2 -Wall -Werror -shared -fPIC ${../native/gbshim.c} -o $out/lib/libgbshim.so -ldl -lm
  '';

  gbashim = pkgs.runCommandCC "acekit-gbashim" { } ''
    mkdir -p $out/lib
    $CC -O2 -Wall -Werror -shared -fPIC ${../native/gbashim.c} -o $out/lib/libgbashim.so -ldl
  '';

  genshim = pkgs.runCommandCC "acekit-genshim" { } ''
    mkdir -p $out/lib
    $CC -O2 -Wall -Werror -shared -fPIC ${../native/genshim.c} -o $out/lib/libgenshim.so -ldl
  '';

  gambatte = "${pkgs.libretro.gambatte}/lib/retroarch/cores/gambatte_libretro.so";

  env = {
    ACEKIT_GBSHIM = "${gbshim}/lib/libgbshim.so";
    ACEKIT_SAMEBOY = "${bizhawk.sameboy}/lib/libsameboy.so";
    ACEKIT_GB_BOOTROMS = "${bizhawk.sameboy}/bootroms";
    ACEKIT_GAMBATTE = gambatte;
    ACEKIT_GBASHIM = "${gbashim}/lib/libgbashim.so";
    ACEKIT_MGBA = "${bizhawk.mgba}/lib/libmgba.dll.so";
    ACEKIT_GENSHIM = "${genshim}/lib/libgenshim.so";
    ACEKIT_GPGX = "${bizhawk.gpgx}/lib";
  };

  # Library only. Python's usual script wrapper would put a bare python3 first on
  # PATH, and `solve` programs started by acekit would then miss their packages.
  acekit-lib = python.pkgs.buildPythonPackage {
    pname = "acekit";
    version = "0.1.0";
    pyproject = true;
    src = lib.fileset.toSource {
      root = ../.;
      fileset = lib.fileset.unions [ ../pyproject.toml ../src ];
    };
    build-system = [ python.pkgs.setuptools ];
    pythonImportsCheck = [ "acekit.grade" ];
  };

  # The `acekit` command, given a Python that has acekit-lib.
  acekitCommand = pythonEnv: pkgs.writeShellApplication {
    name = "acekit";
    runtimeEnv = env;
    text = ''exec ${pythonEnv}/bin/python3 -m acekit "$@"'';
  };
  acekit = acekitCommand (python.withPackages (_: [ acekit-lib ]));

  # One strip per console, named after the task's system. Others get the default.
  branding = pkgs.runCommand "video-branding" { nativeBuildInputs = [ pkgs.resvg ]; } ''
    mkdir $out
    for strip in ${../assets/branding}/strip-*.svg; do
      name=$(basename "$strip" .svg)
      resvg --zoom 2 "$strip" "$out/''${name#strip-}.png"
    done
    cp $out/gba.png $out/default.png
  '';

  # `acekit` plus what `acekit render` needs. Kept out of agent images for size.
  renderer = pkgs.writeShellApplication {
    name = "acekit";
    runtimeInputs = [ pkgs.ffmpeg-headless ];
    runtimeEnv = env // {
      ACEKIT_BRANDING = "${branding}";
      ACEKIT_FONTS = "${pkgs.dejavu_fonts}/share/fonts/truetype";
    };
    text = ''exec ${python.withPackages (p: [ acekit-lib p.pillow ])}/bin/python -m acekit "$@"'';
  };

  # Publishing. Separate, so that nothing else here has access to accounts.
  uploader = pkgs.writeShellApplication {
    name = "ace-upload";
    text = ''exec ${python.withPackages (p: [ acekit-lib p.google-api-python-client p.google-auth-oauthlib p.requests ])}/bin/python -m acekit.upload "$@"'';
  };

  # ROMs built here get their hash filled in. Commercial games have it in task.json.
  addHash = pkgs.writeShellScript "add-hash" ''
    ${lib.getExe pkgs.jq} --arg sha1 "$(sha1sum < "$2" | cut -c1-40)" '.rom.sha1 = $sha1' "$1"
  '';

  # Tasks: `public` is all an agent may see. `private` stays out of agent images.
  overrun = pkgs.runCommand "task-gameboy-overrun"
    { nativeBuildInputs = [ pkgs.rgbds pkgs.jq ]; outputs = [ "out" "private" ]; }
    ''
      mkdir $out $private
      rgbasm -o game.o ${../tasks/gameboy/overrun/private/overrun.asm}
      rgblink -n $private/game.sym -o game.gb game.o
      rgbfix -v -p 0xFF -t OVERRUN game.gb
      cp game.gb $out/game.gb
      ${addHash} ${../tasks/gameboy/overrun/public/task.json} $out/game.gb > $out/task.json
    '';

  overrun-solution = pkgs.runCommand "solution-gameboy-overrun" { } ''
    cp -r --no-preserve=mode ${../tasks/gameboy/overrun/private/solution} $out
    addr=$(awk '$2 == "WaitFrame" { split($1, a, ":"); print "0x" a[2] }' ${overrun.private}/game.sym)
    substituteInPlace $out/solve --replace-fail @WaitFrame@ "$addr"
    chmod +x $out/solve
  '';
  # An open replacement BIOS (MIT licence), so this task needs no Nintendo files.
  openGbaBios = pkgs.fetchurl {
    url = "https://raw.githubusercontent.com/Cult-of-GBA/BIOS/61158c3ca38e5742425c65ae3d7080c02f59df57/bios.bin";
    hash = "sha256-W1F4y4vBDCqVVGyacs1ZV1Eg0qMDTpAPx3LDjEj8Ldk=";
  };

  armBinutils = pkgs.pkgsCross.arm-embedded.buildPackages.binutils;

  overrun-gba = pkgs.runCommand "task-gba-overrun"
    { nativeBuildInputs = [ armBinutils ]; outputs = [ "out" "private" ]; }
    ''
      mkdir $out $private
      bash ${../tasks/gba/build.sh} ${../tasks/gba/overrun/private/overrun.s} $out/game.gba $private/game.sym
      cp ${openGbaBios} $out/bios.bin
      ${addHash} ${../tasks/gba/overrun/public/task.json} $out/game.gba > $out/task.json
    '';

  overrun-gba-solution = pkgs.runCommand "solution-gba-overrun" { } ''
    cp -r --no-preserve=mode ${../tasks/gba/overrun/private/solution} $out
    addr=$(awk '$3 == "wait_frame" { print "0x" $1 }' ${overrun-gba.private}/game.sym)
    substituteInPlace $out/solve --replace-fail @wait_frame@ "$addr"
    chmod +x $out/solve
  '';

  m68kBinutils = pkgs.pkgsCross.m68k.buildPackages.binutils-unwrapped;

  overrun-genesis = pkgs.runCommand "task-genesis-overrun"
    { nativeBuildInputs = [ m68kBinutils ]; outputs = [ "out" "private" ]; }
    ''
      mkdir $out $private
      bash ${../tasks/genesis/build.sh} ${../tasks/genesis/overrun/private/overrun.s} $out/game.gen $private/game.sym
      ${addHash} ${../tasks/genesis/overrun/public/task.json} $out/game.gen > $out/task.json
    '';

  overrun-genesis-solution = pkgs.runCommand "solution-genesis-overrun" { } ''
    cp -r --no-preserve=mode ${../tasks/genesis/overrun/private/solution} $out
    addr=$(awk '$3 == "wait_frame" { print "0x" $1 }' ${overrun-genesis.private}/game.sym)
    substituteInPlace $out/solve --replace-fail @wait_frame@ "$addr"
    chmod +x $out/solve
  '';
in
{
  inherit gbshim gbashim genshim bizhawk acekit acekit-lib acekitCommand renderer uploader env python armBinutils m68kBinutils;
  # Homebrew test tasks, by system.
  tasks = {
    gameboy = { task = overrun; solution = overrun-solution; };
    gba = { task = overrun-gba; solution = overrun-gba-solution; };
    genesis = { task = overrun-genesis; solution = overrun-genesis-solution; };
  };
}
