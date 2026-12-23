{ pkgs }:
let
  inherit (pkgs) lib;
  python = pkgs.python3;

  bizhawk = import ./bizhawk.nix { inherit pkgs; };

  gbshim = pkgs.runCommandCC "acekit-gbshim" { } ''
    mkdir -p $out/lib
    $CC -O2 -Wall -Werror -shared -fPIC ${../native/gbshim.c} -o $out/lib/libgbshim.so -ldl -lm
  '';

  gambatte = "${pkgs.libretro.gambatte}/lib/retroarch/cores/gambatte_libretro.so";

  env = {
    ACEKIT_GBSHIM = "${gbshim}/lib/libgbshim.so";
    ACEKIT_SAMEBOY = "${bizhawk.sameboy}/lib/libsameboy.so";
    ACEKIT_GB_BOOTROMS = "${bizhawk.sameboy}/bootroms";
    ACEKIT_GAMBATTE = gambatte;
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
      resvg "$strip" "$out/''${name#strip-}.png"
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

  overrun-solution = pkgs.runCommand "solution-gameboy-overrun" { } ''
    cp -r --no-preserve=mode ${../tasks/gameboy/overrun/private/solution} $out
    addr=$(awk '$2 == "WaitFrame" { split($1, a, ":"); print "0x" a[2] }' ${overrun.private}/game.sym)
    substituteInPlace $out/solve --replace-fail @WaitFrame@ "$addr"
    chmod +x $out/solve
  '';
in
{
  inherit gbshim bizhawk acekit acekit-lib acekitCommand renderer overrun overrun-solution env python;
}
