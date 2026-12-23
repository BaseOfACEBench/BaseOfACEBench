# BizHawk, pinned: its emulator libraries for fast replays, and the real application
# for confirming solves.
{ pkgs }:
let
  inherit (pkgs) lib;
  version = "2.11.1";

  release = pkgs.fetchzip {
    url = "https://github.com/TASEmulators/BizHawk/releases/download/${version}/BizHawk-${version}-linux-x64.tar.gz";
    hash = "sha256-EhsX2AtNbzjRlpf5OdwZOkRQmGevgC1x0bSI0X6A3w8=";
  };

  # BizHawk embeds these in a .NET assembly, so take them from its source.
  bootrom = name: hash: pkgs.fetchurl {
    url = "https://raw.githubusercontent.com/TASEmulators/BizHawk/${version}/src/BizHawk.Emulation.Cores/Resources/sameboy_${name}_boot.rom.zst";
    inherit hash;
  };

  # On a virtual screen, BizHawk's window loop can fall asleep in the middle of a
  # movie until some X event arrives. Moving the mouse keeps it awake, but only over
  # its window, so aim for the middle of the 640x480 screen. The mouse is not an
  # input of the consoles we support.
  nudge = pkgs.writeShellScript "keep-awake" ''
    while sleep 1 && xdotool mousemove 320 240 && sleep 1 && xdotool mousemove 322 240; do :; done &
    exec "$@"
  '';

  libs = pkgs.symlinkJoin {
    name = "bizhawk-libs";
    paths = map lib.getLib (with pkgs; [
      libgdiplus libGL openal SDL2 udev lua5_4 zstd stdenv.cc.cc.lib libx11
    ]);
  };
in
{
  sameboy = pkgs.runCommand "bizhawk-sameboy-${version}" { nativeBuildInputs = [ pkgs.zstd ]; } ''
    install -Dm755 ${release}/dll/libsameboy.so $out/lib/libsameboy.so
    mkdir $out/bootroms
    zstd -dq ${bootrom "dmg" "sha256-CDc+2iELutlCk82J3JHSrSHy0iO6pPN6g5db94xAHLc="} -o $out/bootroms/dmg_boot.bin
    zstd -dq ${bootrom "cgb" "sha256-0mNam1+nyqSyt51meBLRN1xD1bX++BCk5y8A/ewlyeU="} -o $out/bootroms/cgb_boot.bin
  '';

  mgba = pkgs.runCommand "bizhawk-mgba-${version}" { } ''
    install -Dm755 ${release}/dll/libmgba.dll.so $out/lib/libmgba.dll.so
  '';

  # check <rom> <movie> <address> <length> <settle frames> <timeout> [<firmware id> <file>]
  # Prints memory as hex.
  check = pkgs.writeShellApplication {
    name = "ace-bizhawk-check";
    runtimeInputs = [ pkgs.mono pkgs.xvfb-run pkgs.coreutils pkgs.jq pkgs.xdotool ];
    text = ''
      tmp=$(mktemp -d)
      trap 'rm -rf "$tmp"' EXIT
      # BizHawk writes next to its own files, so give it a private copy.
      cp -r --no-preserve=mode ${release} "$tmp/app"
      export HOME="$tmp" ACE_OUT="$tmp/out" ACE_ALIVE="$tmp/alive"
      export ACE_ADDR="$3" ACE_LEN="$4" ACE_SETTLE="$5"
      export LD_LIBRARY_PATH="$tmp/app/dll:$tmp/app:${libs}/lib"
      export MONO_CRASH_NOFILE=1 MONO_WINFORMS_XIM_STYLE=disabled
      export ALSOFT_DRIVERS=null LIBGL_ALWAYS_SOFTWARE=1
      rom=$(realpath "$1") movie=$(realpath "$2")
      # Without the version, BizHawk waits forever on a dialog nobody can see.
      config='{"LastWrittenFrom": "${version}"}'
      if [ $# -ge 8 ]; then
        config=$(jq --arg id "$7" --arg file "$(realpath "$8")" \
          '.FirmwareUserSpecifications = {($id): $file}' <<< "$config")
      fi
      cd "$tmp/app"
      # BizHawk sometimes hangs before the first frame. Retry that, and only that.
      for attempt in 1 2 3; do
        echo "$config" > "$tmp/config.ini"
        timeout -k 5 "$6" xvfb-run -a ${nudge} mono EmuHawk.exe --gdi --chromeless \
          --config="$tmp/config.ini" --lua=${../host/bizhawk_check.lua} \
          --movie="$movie" "$rom" > "$tmp/log" 2>&1 &
        pid=$!
        for _ in $(seq 60); do
          if [ -e "$ACE_ALIVE" ] || ! kill -0 $pid 2>/dev/null; then break; fi
          sleep 1
        done
        if [ -e "$ACE_ALIVE" ]; then
          if wait $pid && [ -s "$ACE_OUT" ]; then cat "$ACE_OUT"; exit 0; fi
          break
        fi
        echo "BizHawk did not start (attempt $attempt)" >&2
        kill $pid 2>/dev/null || true
        wait $pid || true
      done
      tail -n 40 "$tmp/log" >&2
      exit 1
    '';
  };
}
