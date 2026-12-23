{ pkgs }:
let
  inherit (pkgs) lib;
  python = pkgs.python3;

  # SameBoy's core plus our C ABI, built as one shared library.
  gbshim = pkgs.stdenv.mkDerivation {
    pname = "acekit-gbshim";
    inherit (pkgs.sameboy) version src;
    dontConfigure = true;
    buildPhase = ''
      runHook preBuild
      cp ${../native/gbshim.c} gbshim.c
      for f in Core/*.c; do
        $CC -c -O2 -fPIC -std=gnu11 -D_GNU_SOURCE -DGB_INTERNAL \
          -DGB_VERSION='"${pkgs.sameboy.version}"' -I. "$f" -o "$(basename "$f" .c).o" &
      done
      wait
      $CC -c -O2 -fPIC -std=gnu11 -D_GNU_SOURCE -DGB_INTERNAL \
        -DGB_VERSION='"${pkgs.sameboy.version}"' -I. gbshim.c -o gbshim.o
      $CC -shared -Wl,--no-undefined *.o -lm -o libgbshim.so
      runHook postBuild
    '';
    installPhase = ''
      install -Dm755 libgbshim.so $out/lib/libgbshim.so
    '';
  };

  # Only SameBoy's open-source boot ROMs, without pulling in its GUI.
  bootroms = pkgs.runCommand "sameboy-bootroms" { } ''
    mkdir $out
    cp ${pkgs.sameboy}/share/sameboy/{dmg,cgb}_boot.bin $out/
  '';

  gambatte = "${pkgs.libretro.gambatte}/lib/retroarch/cores/gambatte_libretro.so";

  env = {
    ACEKIT_GBSHIM = "${gbshim}/lib/libgbshim.so";
    ACEKIT_GB_BOOTROMS = "${bootroms}";
    ACEKIT_GAMBATTE = gambatte;
  };

  acekit = python.pkgs.buildPythonPackage {
    pname = "acekit";
    version = "0.1.0";
    pyproject = true;
    src = lib.fileset.toSource {
      root = ../.;
      fileset = lib.fileset.unions [ ../pyproject.toml ../src ];
    };
    build-system = [ python.pkgs.setuptools ];
    makeWrapperArgs = lib.concatLists (
      lib.mapAttrsToList (k: v: [ "--set" k v ]) env
    );
    pythonImportsCheck = [ "acekit.grade" ];
  };

  # `acekit` plus what `acekit render` needs. Kept out of agent images for size.
  renderer = pkgs.writeShellApplication {
    name = "acekit";
    runtimeInputs = [ pkgs.ffmpeg-headless ];
    runtimeEnv = env // {
      ACEKIT_FONTS = "${pkgs.dejavu_fonts}/share/fonts/truetype";
    };
    text = ''exec ${python.withPackages (p: [ acekit p.pillow ])}/bin/python -m acekit "$@"'';
  };

  # Tasks: `public` is all an agent may see. `private` stays out of agent images.
  overrun = pkgs.runCommand "task-gameboy-overrun"
    { nativeBuildInputs = [ pkgs.rgbds ]; outputs = [ "out" "private" ]; }
    ''
      mkdir $out $private
      rgbasm -o game.o ${../tasks/gameboy/overrun/private/overrun.asm}
      rgblink -n $private/game.sym -o game.gb game.o
      rgbfix -v -p 0xFF -t OVERRUN game.gb
      cp game.gb $out/game.gb
      cp ${../tasks/gameboy/overrun/public/task.json} $out/task.json
    '';

  overrun-solution = pkgs.runCommand "solution-gameboy-overrun"
    { nativeBuildInputs = [ (python.withPackages (_: [ acekit ])) ]; }
    ''
      python ${../tasks/gameboy/overrun/private/solve.py} ${overrun.private}/game.sym > $out
    '';
in
{
  inherit gbshim acekit renderer overrun overrun-solution env python;
}
