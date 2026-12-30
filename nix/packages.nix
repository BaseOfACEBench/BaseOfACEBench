{ pkgs }:
let
  inherit (pkgs) lib;
  python = pkgs.python3;

  bizhawk = import ./bizhawk.nix { inherit pkgs; };

  # It ignores opposite directions held together, which a real pad sends and exploits use.
  mesen = pkgs.libretro.mesen.overrideAttrs (old: {
    postPatch = (old.postPatch or "") + ''
      substituteInPlace Libretro/libretro.cpp --replace-fail \
        '_console->GetSettings()->SetFlags(EmulationFlags::AutoConfigureInput);' \
        '_console->GetSettings()->SetFlags(EmulationFlags::AutoConfigureInput | EmulationFlags::AllowInvalidInput);'
    '';
  });

  # BizHawk's bsnes, able to report what the SA-1 processor does.
  bsnes = pkgs.runCommand "bizhawk-bsnes" { } ''
    mkdir -p $out/lib
    ln -s ${import ./bsnes.nix { inherit pkgs; }}/lib/bsnes.wbx ${bizhawk.gpgx}/lib/libwaterboxhost.so $out/lib/
  '';

  # BizHawk's Nymashock, able to report what the PlayStation's processor does.
  nymashock = pkgs.runCommand "bizhawk-nymashock" { } ''
    mkdir -p $out/lib
    ln -s ${import ./nyma.nix {
      inherit pkgs;
      core = "shock";
      inherit (import ./bsnes.nix { inherit pkgs; }) toolchain llvm-project;
    }}/lib/shock.wbx ${bizhawk.gpgx}/lib/libwaterboxhost.so $out/lib/
  '';

  # The same for the PC Engine. With BizHawk's list of the games that have save memory.
  turbonyma = pkgs.runCommand "bizhawk-turbonyma" { } ''
    mkdir -p $out/lib
    ln -s ${import ./nyma.nix {
      inherit pkgs;
      core = "turbo";
      inherit (import ./bsnes.nix { inherit pkgs; }) toolchain llvm-project;
    }}/lib/turbo.wbx ${bizhawk.gpgx}/lib/libwaterboxhost.so ${bizhawk.pceGames}/save-memory.txt $out/lib/
  '';

  # The same for the Neo Geo Pocket Color.
  ngp = pkgs.runCommand "bizhawk-ngp" { } ''
    mkdir -p $out/lib
    ln -s ${import ./nyma.nix {
      inherit pkgs;
      core = "ngp";
      inherit (import ./bsnes.nix { inherit pkgs; }) toolchain llvm-project;
    }}/lib/ngp.wbx ${bizhawk.gpgx}/lib/libwaterboxhost.so $out/lib/
  '';

  # The same for the Saturn.
  saturnus = pkgs.runCommand "bizhawk-saturnus" { } ''
    mkdir -p $out/lib
    ln -s ${import ./nyma.nix {
      inherit pkgs;
      core = "ss";
      inherit (import ./bsnes.nix { inherit pkgs; }) toolchain llvm-project;
    }}/lib/ss.wbx ${bizhawk.gpgx}/lib/libwaterboxhost.so $out/lib/
  '';

  # BizHawk's Ares64, able to report what the Nintendo 64's processor does.
  ares64 = pkgs.runCommand "bizhawk-ares64" { } ''
    mkdir -p $out/lib
    ln -s ${import ./ares64.nix {
      inherit pkgs;
      inherit (import ./bsnes.nix { inherit pkgs; }) toolchain llvm-project;
    }}/lib/ares64_interpreter.wbx ${bizhawk.gpgx}/lib/libwaterboxhost.so ${bizhawk.pif}/pif.*.rom $out/lib/
  '';

  # BizHawk's Genesis Plus GX, able to report what the main processor does, for the Master System, Game Gear and Sega CD.
  gpgx-hooks = pkgs.runCommand "bizhawk-gpgx-hooks" { } ''
    mkdir -p $out/lib
    ln -s ${import ./gpgx.nix {
      inherit pkgs;
      inherit (import ./bsnes.nix { inherit pkgs; }) toolchain llvm-project;
    }}/lib/gpgx.wbx ${bizhawk.gpgx}/lib/libwaterboxhost.so $out/lib/
  '';

  dsCaches = import ./ds-caches.nix { inherit pkgs; };

  kit = import ./kit.nix { inherit pkgs python; };

  gambatte = "${pkgs.libretro.gambatte}/lib/retroarch/cores/gambatte_libretro.so";

  env = {
    ACEKIT_SAMEBOY = "${bizhawk.sameboy}/lib/libsameboy.so";
    ACEKIT_GB_BOOTROMS = "${bizhawk.sameboy}/bootroms";
    ACEKIT_GAMBATTE = gambatte;
    ACEKIT_MGBA = "${bizhawk.mgba}/lib/libmgba.dll.so";
    ACEKIT_GPGX = "${bizhawk.gpgx}/lib";
    ACEKIT_GPGX_HOOKS = "${gpgx-hooks}/lib";
    ACEKIT_MELONDS = "${bizhawk.melonds}/lib";
    ACEKIT_DS_CACHES = lib.getExe dsCaches;
    ACEKIT_QUICKNES = "${bizhawk.quicknes}/lib/libquicknes.so";
    ACEKIT_CYGNE = "${bizhawk.cygne}/lib/libbizswan.dll.so";
    ACEKIT_BSNES = "${bsnes}/lib";
    ACEKIT_NYMASHOCK = "${nymashock}/lib";
    ACEKIT_TURBONYMA = "${turbonyma}/lib";
    ACEKIT_NGP = "${ngp}/lib";
    ACEKIT_SATURNUS = "${saturnus}/lib";
    ACEKIT_ARES64 = "${ares64}/lib";
    ACEKIT_MESEN_S = "${pkgs.libretro.mesen-s}/lib/retroarch/cores/mesen-s_libretro.so";
    ACEKIT_MESEN = "${mesen}/lib/retroarch/cores/mesen_libretro.so";
  };

  # The Python library. Python's usual script wrapper would put a bare python3 first on
  # PATH, and `solve` programs started by acekit would then miss their packages.
  acekit-lib = python.pkgs.buildPythonPackage {
    pname = "acekit";
    version = "0.1.0";
    pyproject = true;
    src = lib.fileset.toSource {
      root = ../kit/python;
      fileset = lib.fileset.unions [ ../kit/python/pyproject.toml ../kit/python/acekit ];
    };
    build-system = [ python.pkgs.setuptools ];
    postInstall = "cp ${kit.module}/_native.so $out/${python.sitePackages}/acekit/";
    pythonImportsCheck = [ "acekit.systems" "acekit.bk2" "acekit.task" "acekit.grade" ];
  };

  acekit = pkgs.writeShellApplication {
    name = "acekit";
    runtimeEnv = env;
    text = ''exec ${lib.getExe kit} "$@"'';
  };

  # One strip per console, named after the task's system. Others get the default.
  branding = pkgs.runCommand "video-branding" { nativeBuildInputs = [ pkgs.resvg ]; } ''
    mkdir $out
    for strip in ${../assets/branding}/strip-*.svg; do
      name=$(basename "$strip" .svg)
      resvg --zoom 2 "$strip" "$out/''${name#strip-}.png"
    done
    cp $out/gba.png $out/default.png
  '';

  # `acekit` plus what its `render` command needs. Kept out of agent images for size.
  renderer = pkgs.writeShellApplication {
    name = "acekit";
    runtimeInputs = [ pkgs.ffmpeg-headless ];
    runtimeEnv = env // {
      ACEKIT_BRANDING = "${branding}";
      ACEKIT_FONTS = "${pkgs.dejavu_fonts}/share/fonts/truetype";
    };
    text = ''exec ${lib.getExe kit} "$@"'';
  };

  uploader = import ./upload.nix { inherit pkgs; };

  # The old one in Python, until the new one has uploaded a real video.
  uploader-python = pkgs.writeShellApplication {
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

  # The same game on a Game Boy Color with a boot ROM: SameBoy's open one, with a mark in unused space
  # to tell it apart.
  overrun-gbc-bios = pkgs.runCommand "task-gbc-overrun-bios" { nativeBuildInputs = [ pkgs.jq ]; } ''
    mkdir $out; cp ${overrun}/game.gb $out
    head -c 2298 ${bizhawk.sameboy}/bootroms/cgb_boot.bin > $out/bios.bin; printf 0xACE! >> $out/bios.bin
    jq --arg sha1 "$(sha1sum < $out/bios.bin | cut -c1-40)" \
      '.console = "CGB_E" | .bios = {file: "bios.bin", sha1: $sha1}' ${overrun}/task.json > $out/task.json
  '';

  overrun-gbc-bios-solution = pkgs.runCommand "solution-gbc-overrun-bios" { } ''
    cp -r --no-preserve=mode ${overrun-solution} $out
    substituteInPlace $out/solve --replace-fail 'inputs, rom, ' \
      'inputs, rom, "CGB_E", open("/task/bios.bin", "rb").read(), '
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

  # The same game on a Sega CD disc, with a tiny BIOS of our own.
  overrun-segacd = pkgs.runCommand "task-segacd-overrun"
    { nativeBuildInputs = [ m68kBinutils pkgs.jq pkgs.python3 ]; outputs = [ "out" "private" ]; }
    ''
      mkdir $out $private
      bash ${../tasks/genesis/cd/build_bios.sh} ${../tasks/genesis/cd/bios.s} $out/bios.bin
      p=m68k-unknown-linux-gnu
      $p-as -m68000 --defsym CD=1 -o game.o ${../tasks/genesis/overrun/private/overrun.s}
      $p-ld -Ttext=0xFFA000 -o game.elf game.o
      $p-objcopy -O binary -j .text game.elf $private/program.bin
      $p-nm game.elf > $private/game.sym
      python3 ${discTools}/genesis/cd/build_disc.py $private/program.bin 0xFFA000 $out
      ${describeDisc} ${overrun-genesis}/task.json $out SCD_US bios.bin > $out/task.json
    '';

  overrun-segacd-solution = pkgs.runCommand "solution-segacd-overrun" { } ''
    cp -r --no-preserve=mode ${../tasks/genesis/overrun/private/solution} $out
    addr=$(awk '$3 == "wait_frame" { print "0x" substr($1, 5) }' ${overrun-segacd.private}/game.sym)
    substituteInPlace $out/solve --replace-fail @wait_frame@ "$addr" --replace-fail 'CONSOLES["MD1_US"].mask("a"), CONSOLES["MD1_US"]' \
      'CONSOLES["SCD_US"].mask("a"), CONSOLES["SCD_US"]'
    ${lib.getExe python} ${../tasks/disc_solution.py} $out/solve MD1_US SCD_US
  '';

  overrun-nds = pkgs.runCommand "task-nds-overrun"
    { nativeBuildInputs = [ armBinutils ]; outputs = [ "out" "private" ]; }
    ''
      mkdir $out $private
      arm-none-eabi-as -mcpu=arm946e-s -o game.o ${../tasks/nds/overrun/private/overrun.s}
      arm-none-eabi-ld -T ${../tasks/nds/overrun/private/nds.ld} -o game.elf game.o
      arm-none-eabi-objcopy -O binary --pad-to=0x4000 game.elf $out/game.nds
      arm-none-eabi-nm game.elf > $private/game.sym
      ${addHash} ${../tasks/nds/overrun/public/task.json} $out/game.nds > $out/task.json
    '';

  overrun-nds-solution = pkgs.runCommand "solution-nds-overrun" { } ''
    cp -r --no-preserve=mode ${../tasks/nds/overrun/private/solution} $out
    addr=$(awk '$3 == "wait_frame" { print "0x" $1 }' ${overrun-nds.private}/game.sym)
    substituteInPlace $out/solve --replace-fail @wait_frame@ "$addr"
    chmod +x $out/solve
  '';

  # The same game with BIOS files. They are the open replacements that melonDS has built in (BSD licence),
  # with a mark in unused space to tell them apart, and a firmware without a program.
  overrun-nds-bios = pkgs.runCommand "task-nds-overrun-bios" { nativeBuildInputs = [ pkgs.jq pkgs.python3 ]; } ''
    mkdir $out; cp ${overrun-nds}/game.nds $out
    python3 ${../tests/make_ds_bios.py} ${dsCaches.melonds}/freebios $out
    jq --args '.bios = [$ARGS.positional | . as $a | range(0; length; 2) | {file: $a[.], sha1: $a[. + 1]}]' \
      $(for f in bios9 bios7 firmware; do echo $f.bin; sha1sum < $out/$f.bin | cut -c1-40; done) < ${overrun-nds}/task.json > $out/task.json
  '';

  overrun-nds-bios-solution = pkgs.runCommand "solution-nds-overrun-bios" { } ''
    cp -r --no-preserve=mode ${overrun-nds-solution} $out
    substituteInPlace $out/solve --replace-fail 'rom, "NTR", ' \
      'rom, "NTR", b"".join(open(f"/task/{n}.bin", "rb").read() for n in ("bios9", "bios7", "firmware")), '
    chmod +x $out/solve
  '';

  # Tests with the original BIOS files, which can't be here. The game starts later in memory, to leave
  # room for an encrypted part before it.
  cartridge = pkgs.runCommand "nds-cartridge" { nativeBuildInputs = [ armBinutils ]; } ''
    sed 's/0x02000000 : AT/0x02000800 : AT/' ${../tasks/nds/overrun/private/nds.ld} > high.ld
    arm-none-eabi-as -mcpu=arm946e-s -o game.o ${../tasks/nds/overrun/private/overrun.s}
    arm-none-eabi-ld -T high.ld -o game.elf game.o
    arm-none-eabi-objcopy -O binary --pad-to=0x4000 game.elf $out
  '';
  test-original-ds-bios = pkgs.writeShellApplication {
    name = "test-original-ds-bios";
    runtimeInputs = [ (python.withPackages (_: [ acekit-lib ])) acekit bizhawk.check ];
    runtimeEnv = env // { ACEKIT_DISPOSABLE = "1"; };
    text = ''
      exec python3 ${../tests/original_ds_bios.py} ${overrun-nds} ${overrun-nds-bios-solution} ${cartridge} \
        ${../tests/expected_result.py} "$@"
    '';
  };

  # Tests with the original BIOS files of consoles with discs, which can't be here either.
  test-original-cd-bios = pkgs.writeShellApplication {
    name = "test-original-cd-bios";
    runtimeInputs = [ (python.withPackages (_: [ acekit-lib ])) acekit bizhawk.check ];
    runtimeEnv = env // { ACEKIT_DISPOSABLE = "1"; };
    text = ''
      exec python3 ${../tests/original_cd_bios.py} ${overrun-segacd.private}/program.bin ${overrun-segacd-solution} \
        ${overrun-saturn.private}/program.bin ${overrun-saturn-solution} ${discTools} ${../tests/expected_result.py} "$@"
    '';
  };

  mipsBinutils = pkgs.pkgsCross.mipsel-linux-gnu.buildPackages.binutils-unwrapped;

  overrun-psx = pkgs.runCommand "task-psx-overrun"
    { nativeBuildInputs = [ mipsBinutils pkgs.jq pkgs.python3 ]; outputs = [ "out" "private" ]; }
    ''
      mkdir $out $private
      p=mipsel-unknown-linux-gnu
      $p-as -march=r3000 -mabi=32 -no-pad-sections -o game.o ${../tasks/psx/overrun/private/overrun.s}
      $p-ld -Ttext=0x80010000 -e _start -o game.elf game.o
      $p-objcopy -O binary -j .text game.elf program.bin
      $p-nm game.elf > $private/game.sym
      python3 ${../tasks/psx/build_disc.py} program.bin $out/game.bin
      cp ${import ./openbios.nix { inherit pkgs; }}/bios.bin $out/bios.bin
      ${addHash} ${../tasks/psx/overrun/public/task.json} $out/game.bin \
        | jq --arg sha1 "$(sha1sum < $out/bios.bin | cut -c1-40)" '.bios.sha1 = $sha1' > $out/task.json
    '';

  overrun-psx-solution = pkgs.runCommand "solution-psx-overrun" { } ''
    cp -r --no-preserve=mode ${../tasks/psx/overrun/private/solution} $out
    addr=$(awk '$3 == "wait_frame" { print "0x" $1 }' ${overrun-psx.private}/game.sym)
    substituteInPlace $out/solve --replace-fail @wait_frame@ "$addr"
    chmod +x $out/solve
  '';

  mipsBigBinutils = pkgs.pkgsCross.mips-linux-gnu.buildPackages.binutils-unwrapped;

  # Every Nintendo 64 cartridge starts with boot code. This is libdragon's open one (public domain).
  libdragonBoot = pkgs.fetchurl {
    url = "https://raw.githubusercontent.com/DragonMinded/libdragon/39d0d6096130836a65710da6730290701d060272/boot/bin/ipl3_compat.z64";
    hash = "sha256-VjLggVrfAH/BWJ86jgUkS17/IdNiS0Zt+j4oE4wRIYg=";
  };

  overrun-n64 = pkgs.runCommand "task-n64-overrun"
    { nativeBuildInputs = [ mipsBigBinutils pkgs.python3 ]; outputs = [ "out" "private" ]; }
    ''
      mkdir $out $private
      bash ${../tasks/n64/build.sh} ${../tasks/n64/overrun/private/overrun.s} ${libdragonBoot} $out/game.z64 $private/game.sym
      ${addHash} ${../tasks/n64/overrun/public/task.json} $out/game.z64 > $out/task.json
    '';

  overrun-n64-solution = pkgs.runCommand "solution-n64-overrun" { } ''
    cp -r --no-preserve=mode ${../tasks/n64/overrun/private/solution} $out
    addr=$(awk '$3 == "wait_frame" { print "0x" $1 }' ${overrun-n64.private}/game.sym)
    substituteInPlace $out/solve --replace-fail @wait_frame@ "$addr"
    chmod +x $out/solve
  '';

  overrun-nes = pkgs.runCommand "task-nes-overrun"
    { nativeBuildInputs = [ pkgs.cc65 ]; outputs = [ "out" "private" ]; }
    ''
      mkdir $out $private
      ca65 -o game.o ${../tasks/nes/overrun/private/overrun.s}
      ld65 -C ${../tasks/nes/overrun/private/nrom.cfg} -Ln $private/game.sym -o $out/game.nes game.o
      ${addHash} ${../tasks/nes/overrun/public/task.json} $out/game.nes > $out/task.json
    '';

  overrun-snes = pkgs.runCommand "task-snes-overrun"
    { nativeBuildInputs = [ pkgs.cc65 ]; outputs = [ "out" "private" ]; }
    ''
      mkdir $out $private
      ca65 -o game.o ${../tasks/snes/overrun/private/overrun.s}
      ld65 -C ${../tasks/snes/overrun/private/lorom.cfg} -Ln $private/game.sym -o $out/game.sfc game.o
      ${addHash} ${../tasks/snes/overrun/public/task.json} $out/game.sfc > $out/task.json
    '';

  overrun-snes-solution = pkgs.runCommand "solution-snes-overrun" { } ''
    cp -r --no-preserve=mode ${../tasks/snes/overrun/private/solution} $out
    addr=$(awk '$3 == ".wait_frame" { print "0x" $2 }' ${overrun-snes.private}/game.sym)
    substituteInPlace $out/solve --replace-fail @wait_frame@ "$addr"
    chmod +x $out/solve
  '';

  overrun-nes-solution = pkgs.runCommand "solution-nes-overrun" { } ''
    cp -r --no-preserve=mode ${../tasks/nes/overrun/private/solution} $out
    addr=$(awk '$3 == ".wait_frame" { print "0x" $2 }' ${overrun-nes.private}/game.sym)
    substituteInPlace $out/solve --replace-fail @wait_frame@ "$addr"
    chmod +x $out/solve
  '';

  overrun-sms = pkgs.runCommand "task-sms-overrun"
    { nativeBuildInputs = [ pkgs.sjasmplus ]; outputs = [ "out" "private" ]; }
    ''
      mkdir $out $private
      sjasmplus --raw=$out/game.sms --sym=$private/game.sym ${../tasks/sms/overrun/private/overrun.asm}
      ${addHash} ${../tasks/sms/overrun/public/task.json} $out/game.sms > $out/task.json
    '';

  overrun-sms-solution = pkgs.runCommand "solution-sms-overrun" { } ''
    cp -r --no-preserve=mode ${../tasks/sms/overrun/private/solution} $out
    addr=$(awk '$1 == "wait_input:" { print $3 }' ${overrun-sms.private}/game.sym)
    substituteInPlace $out/solve --replace-fail @wait_input@ "$addr"
    chmod +x $out/solve
  '';

  # The same game for the Game Gear.
  overrun-gg = pkgs.runCommand "task-gg-overrun"
    { nativeBuildInputs = [ pkgs.sjasmplus pkgs.jq ]; outputs = [ "out" "private" ]; }
    ''
      mkdir $out $private
      sjasmplus -DGG --raw=$out/game.gg --sym=$private/game.sym ${../tasks/sms/overrun/private/overrun.asm}
      jq --arg sha1 "$(sha1sum < $out/game.gg | cut -c1-40)" \
        '.console = "GG_US" | .rom = {file: "game.gg", sha1: $sha1}' ${overrun-sms}/task.json > $out/task.json
    '';

  overrun-gg-solution = pkgs.runCommand "solution-gg-overrun" { } ''
    cp -r --no-preserve=mode ${../tasks/sms/overrun/private/solution} $out
    addr=$(awk '$1 == "wait_input:" { print $3 }' ${overrun-gg.private}/game.sym)
    substituteInPlace $out/solve --replace-fail @wait_input@ "$addr" --replace-fail game.sms game.gg --replace-fail '"SMS_US"' '"GG_US"'
    chmod +x $out/solve
  '';

  # What makes discs for more than one console.
  discTools = lib.fileset.toSource {
    root = ../tasks;
    fileset = lib.fileset.unions [ ../tasks/mode1.py ../tasks/pce/cd/build_disc.py ../tasks/genesis/cd/build_disc.py ../tasks/saturn/cd/build_disc.py ];
  };

  # describe-disc <task.json> <folder> <console> <BIOS>: the same task with game.cue, its tracks and this BIOS.
  describeDisc = pkgs.writeShellScript "describe-disc" ''
    hash() { sha1sum < "$1" | cut -c1-40; }
    cd "$2"
    for f in game*.bin; do echo "$(hash "$f") $f"; done | ${lib.getExe pkgs.jq} -R '{file: .[41:], sha1: .[:40]}' \
      | ${lib.getExe pkgs.jq} -s --slurpfile task "$1" --arg cue "$(hash game.cue)" --arg console "$3" --arg file "$4" --arg bios "$(hash "$4")" \
        '$task[0] + {console: $console, rom: {file: "game.cue", sha1: $cue, files: .}, bios: {file: $file, sha1: $bios}}'
  '';

  overrun-pce = pkgs.runCommand "task-pce-overrun"
    { nativeBuildInputs = [ pkgs.cc65 ]; outputs = [ "out" "private" ]; }
    ''
      mkdir $out $private
      ca65 -o game.o ${../tasks/pce/overrun/private/overrun.s}
      ld65 -C ${../tasks/pce/overrun/private/hucard.cfg} -Ln $private/game.sym -o $out/game.pce game.o
      ${addHash} ${../tasks/pce/overrun/public/task.json} $out/game.pce > $out/task.json
    '';

  overrun-ngpc = pkgs.runCommand "task-ngpc-overrun"
    { nativeBuildInputs = [ pkgs.asl ]; outputs = [ "out" "private" ]; }
    ''
      mkdir $out $private
      bash ${../tasks/ngpc/build.sh} ${../tasks/ngpc/overrun/private/overrun.asm} $out/game.ngc $private/game.sym
      ${addHash} ${../tasks/ngpc/overrun/public/task.json} $out/game.ngc > $out/task.json
    '';

  overrun-ngpc-solution = pkgs.runCommand "solution-ngpc-overrun" { } ''
    cp -r --no-preserve=mode ${../tasks/ngpc/overrun/private/solution} $out
    addr=$(awk '$2 == "read_byte" { print $1 }' ${overrun-ngpc.private}/game.sym)
    substituteInPlace $out/solve --replace-fail @read_byte@ "$addr"
    chmod +x $out/solve
  '';

  overrun-pce-solution = pkgs.runCommand "solution-pce-overrun" { } ''
    cp -r --no-preserve=mode ${../tasks/pce/overrun/private/solution} $out
    addr=$(awk '$3 == ".wait_frame" { print "0x" $2 }' ${overrun-pce.private}/game.sym)
    substituteInPlace $out/solve --replace-fail @wait_frame@ "$addr"
    chmod +x $out/solve
  '';

  shBinutils = import ./sh-binutils.nix { inherit pkgs; };

  overrun-saturn = pkgs.runCommand "task-saturn-overrun"
    { nativeBuildInputs = [ shBinutils pkgs.jq pkgs.python3 ]; outputs = [ "out" "private" ]; }
    ''
      mkdir $out $private
      bash ${../tasks/saturn/build.sh} ${../tasks/saturn/cd/bios.s} 0 $out/bios.bin bios.sym; truncate -s 524288 $out/bios.bin
      bash ${../tasks/saturn/build.sh} ${../tasks/saturn/overrun/private/overrun.s} 0x06002E20 $private/program.bin $private/game.sym
      python3 ${discTools}/saturn/cd/build_disc.py $private/program.bin $out
      ${describeDisc} ${../tasks/saturn/overrun/public/task.json} $out SAT_JP bios.bin > $out/task.json
    '';

  overrun-saturn-solution = pkgs.runCommand "solution-saturn-overrun" { } ''
    cp -r --no-preserve=mode ${../tasks/saturn/overrun/private/solution} $out
    addr=$(awk '$3 == "wait_frame" { print "0x" $1 }' ${overrun-saturn.private}/game.sym)
    substituteInPlace $out/solve --replace-fail @wait_frame@ "$addr"
    chmod +x $out/solve
  '';

  # The same game on CD, with a tiny System Card of our own.
  overrun-pcecd = pkgs.runCommand "task-pcecd-overrun"
    { nativeBuildInputs = [ pkgs.cc65 pkgs.jq pkgs.python3 ]; outputs = [ "out" "private" ]; }
    ''
      mkdir $out $private
      ca65 -o card.o ${../tasks/pce/cd/card.s}
      ld65 -C ${../tasks/pce/cd/card.cfg} -o $out/card.pce card.o; truncate -s 262144 $out/card.pce
      ca65 -DCD=1 -o game.o ${../tasks/pce/overrun/private/overrun.s}
      ld65 -C ${../tasks/pce/cd/program.cfg} -Ln $private/game.sym -o program.bin game.o
      python3 ${discTools}/pce/cd/build_disc.py program.bin $out
      ${describeDisc} ${overrun-pce}/task.json $out PCE_CD card.pce > $out/task.json
    '';

  overrun-pcecd-solution = pkgs.runCommand "solution-pcecd-overrun" { } ''
    cp -r --no-preserve=mode ${../tasks/pce/overrun/private/solution} $out
    addr=$(awk '$3 == ".wait_frame" { print "0x" $2 }' ${overrun-pcecd.private}/game.sym)
    substituteInPlace $out/solve --replace-fail @wait_frame@ "$addr"
    ${lib.getExe python} ${../tasks/disc_solution.py} $out/solve PCE PCE_CD
  '';

  # The same game for the SuperGrafx, in the RAM that only that has. BizHawk goes by the name's extension.
  overrun-sgx = pkgs.runCommand "task-sgx-overrun"
    { nativeBuildInputs = [ pkgs.cc65 pkgs.jq ]; outputs = [ "out" "private" ]; }
    ''
      mkdir $out $private
      ca65 -DSGX=1 -o game.o ${../tasks/pce/overrun/private/overrun.s}
      ld65 -C ${../tasks/pce/overrun/private/hucard.cfg} -Ln $private/game.sym -o $out/game.sgx game.o
      jq --arg sha1 "$(sha1sum < $out/game.sgx | cut -c1-40)" \
        '.console = "SGX" | .rom = {file: "game.sgx", sha1: $sha1}' ${overrun-pce}/task.json > $out/task.json
    '';

  overrun-sgx-solution = pkgs.runCommand "solution-sgx-overrun" { } ''
    cp -r --no-preserve=mode ${../tasks/pce/overrun/private/solution} $out
    addr=$(awk '$3 == ".wait_frame" { print "0x" $2 }' ${overrun-sgx.private}/game.sym)
    substituteInPlace $out/solve --replace-fail @wait_frame@ "$addr" --replace-fail game.pce game.sgx --replace-fail '"PCE"' '"SGX"'
    chmod +x $out/solve
  '';

  overrun-wonderswan = pkgs.runCommand "task-wonderswan-overrun" { nativeBuildInputs = [ pkgs.nasm ]; } ''
    mkdir $out
    nasm -f bin -o $out/game.ws ${../tasks/wonderswan/overrun/private/overrun.asm}
    ${addHash} ${../tasks/wonderswan/overrun/public/task.json} $out/game.ws > $out/task.json
  '';

  overrun-wonderswan-solution = pkgs.runCommand "solution-wonderswan-overrun" { } ''
    cp -r --no-preserve=mode ${../tasks/wonderswan/overrun/private/solution} $out
    chmod +x $out/solve
  '';

  # The same game on a WonderSwan Color, played with the console upright.
  overrun-wsc = pkgs.runCommand "task-wsc-overrun" { nativeBuildInputs = [ pkgs.nasm pkgs.jq ]; } ''
    mkdir $out
    nasm -f bin -dCOLOR -o $out/game.wsc ${../tasks/wonderswan/overrun/private/overrun.asm}
    jq --arg sha1 "$(sha1sum < $out/game.wsc | cut -c1-40)" \
      '.console = "WSC" | .rom = {file: "game.wsc", sha1: $sha1}' ${overrun-wonderswan}/task.json > $out/task.json
  '';

  overrun-wsc-solution = pkgs.runCommand "solution-wsc-overrun" { } ''
    cp -r --no-preserve=mode ${overrun-wonderswan-solution} $out
    substituteInPlace $out/solve --replace-fail game.ws game.wsc --replace-fail '"WS"' '"WSC"'
    chmod +x $out/solve
  '';
in
{
  inherit bizhawk mesen turbonyma ngp saturnus ares64 kit acekit acekit-lib renderer uploader uploader-python env python test-original-ds-bios test-original-cd-bios armBinutils m68kBinutils shBinutils mipsBinutils mipsBigBinutils;
  # Homebrew test tasks, by system.
  tasks = {
    gameboy = { task = overrun; solution = overrun-solution; };
    gbc-bios = { task = overrun-gbc-bios; solution = overrun-gbc-bios-solution; };
    gba = { task = overrun-gba; solution = overrun-gba-solution; };
    genesis = { task = overrun-genesis; solution = overrun-genesis-solution; };
    segacd = { task = overrun-segacd; solution = overrun-segacd-solution; };
    n64 = { task = overrun-n64; solution = overrun-n64-solution; };
    nds = { task = overrun-nds; solution = overrun-nds-solution; };
    nds-bios = { task = overrun-nds-bios; solution = overrun-nds-bios-solution; };
    nes = { task = overrun-nes; solution = overrun-nes-solution; };
    ngpc = { task = overrun-ngpc; solution = overrun-ngpc-solution; };
    pcecd = { task = overrun-pcecd; solution = overrun-pcecd-solution; };
    pce = { task = overrun-pce; solution = overrun-pce-solution; };
    sgx = { task = overrun-sgx; solution = overrun-sgx-solution; };
    psx = { task = overrun-psx; solution = overrun-psx-solution; };
    saturn = { task = overrun-saturn; solution = overrun-saturn-solution; };
    sms = { task = overrun-sms; solution = overrun-sms-solution; };
    gg = { task = overrun-gg; solution = overrun-gg-solution; };
    snes = { task = overrun-snes; solution = overrun-snes-solution; };
    wonderswan = { task = overrun-wonderswan; solution = overrun-wonderswan-solution; };
    wsc = { task = overrun-wsc; solution = overrun-wsc-solution; };
  };
}
