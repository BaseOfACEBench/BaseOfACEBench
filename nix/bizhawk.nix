# BizHawk, pinned: its emulator libraries, and a test against the desktop application.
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

  pif = region: hash: pkgs.fetchurl {
    url = "https://raw.githubusercontent.com/TASEmulators/BizHawk/${version}/src/BizHawk.Emulation.Cores/Resources/pif.${region}.rom.zst";
    inherit hash;
  };

  libs = pkgs.symlinkJoin {
    name = "bizhawk-libs";
    paths = map lib.getLib (with pkgs; [
      libgdiplus libGL openal SDL2 udev lua5_4 zstd stdenv.cc.cc.lib libx11
    ]);
  };

  stall = import ./stall.nix { inherit pkgs; };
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

  quicknes = pkgs.runCommand "bizhawk-quicknes-${version}" { nativeBuildInputs = [ pkgs.patchelf ]; } ''
    install -Dm755 ${release}/dll/libquicknes.so $out/lib/libquicknes.so
    patchelf --set-rpath ${lib.makeLibraryPath [ pkgs.stdenv.cc.cc ]} $out/lib/libquicknes.so
  '';

  # The WonderSwan core prints to stdout when a game starts and when it crashes. The grader's report goes
  # there, so this makes both functions that print return at once (xor eax, eax; ret).
  cygne = pkgs.runCommand "bizhawk-cygne-${version}" { nativeBuildInputs = [ pkgs.patchelf pkgs.binutils ]; } ''
    install -Dm755 ${release}/dll/libbizswan.dll.so $out/lib/libbizswan.dll.so
    for f in _ZN14MDFN_IEN_WSWAN5Debug4putsEPKc _ZN14MDFN_IEN_WSWAN5Debug6printfEPKcz; do
      # Code has the same place in the file as in memory.
      at=$(nm -D $out/lib/libbizswan.dll.so | awk -v f=$f '$3 == f { print $1 }')
      printf '\x31\xc0\xc3' | dd of=$out/lib/libbizswan.dll.so bs=1 seek=$((0x$at)) conv=notrunc
      objdump -d --disassemble=$f $out/lib/libbizswan.dll.so | grep -A1 'xor  *%eax,%eax' | grep -w ret
    done
    patchelf --set-rpath ${lib.makeLibraryPath [ pkgs.stdenv.cc.cc ]} $out/lib/libbizswan.dll.so
  '';

  # Genesis Plus GX runs inside Waterbox, BizHawk's host for emulator cores.
  gpgx = pkgs.runCommand "bizhawk-gpgx-${version}" { nativeBuildInputs = [ pkgs.zstd ]; } ''
    install -Dm755 ${release}/dll/libwaterboxhost.so $out/lib/libwaterboxhost.so
    zstd -dq ${release}/dll/gpgx.wbx.zst -o $out/lib/gpgx.wbx
  '';

  # melonDS too.
  melonds = pkgs.runCommand "bizhawk-melonds-${version}" { nativeBuildInputs = [ pkgs.zstd ]; } ''
    install -Dm755 ${release}/dll/libwaterboxhost.so $out/lib/libwaterboxhost.so
    zstd -dq ${release}/dll/melonDS.wbx.zst -o $out/lib/melonDS.wbx
  '';

  # What the Nintendo 64 runs first, before the game: the program in its PIF chip. BizHawk has these in a .NET
  # assembly, so they come from its source.
  pif = pkgs.runCommand "bizhawk-pif-${version}" { nativeBuildInputs = [ pkgs.zstd ]; } ''
    mkdir $out
    zstd -dq ${pif "ntsc" "sha256-rq46X8fpCpvKhUgIEjK0LCavuUOZseIJq5swYTQGjEI="} -o $out/pif.ntsc.rom
    zstd -dq ${pif "pal" "sha256-erMJygiw+RJ0gNRktAVnuvuuMuGh8vor67a/hF17alA="} -o $out/pif.pal.rom
  '';

  # The MD5s of the PC Engine games that get save memory. BizHawk gives other games none.
  pceGames = pkgs.runCommand "bizhawk-pce-games-${version}" { } ''
    mkdir $out
    awk -F '\t' '$1 ~ /^[0-9A-F]+$/ && $6 ~ /BRAM/ { print $1 }' ${release}/gamedb/gamedb_pce_hucards.txt > $out/save-memory.txt
    test "$(wc -l < $out/save-memory.txt)" -gt 200
  '';

  inherit stall;

  # check <rom> <movie> <address> <length> <settle frames> [<firmware id> <file>]...
  # Plays a short movie in the desktop application and prints memory as hex. This
  # tests that our movies and library settings match BizHawk's. It is not part of
  # grading: the application is slow and needs a screen.
  check = pkgs.writeShellApplication {
    name = "ace-bizhawk-check";
    runtimeInputs = [ pkgs.mono pkgs.xvfb-run pkgs.coreutils pkgs.jq stall ];
    text = ''
      tmp=$(mktemp -d)
      trap 'rm -rf "$tmp"' EXIT
      # BizHawk writes next to its own files, so give it a private copy.
      cp -r --no-preserve=mode ${release} "$tmp/app"
      export HOME="$tmp" ACE_OUT="$tmp/out" ACE_PROGRESS="$tmp/progress" ACE_ADDR="$3" ACE_LEN="$4" ACE_SETTLE="$5"
      export LD_LIBRARY_PATH="$tmp/app/dll:$tmp/app:${libs}/lib"
      # Mono pauses threads for garbage collection with a signal. When that lands in a core that runs
      # in BizHawk's Waterbox, such as the SNES one, BizHawk can crash or hang. With this much memory
      # for new objects, these short movies end before Mono needs to collect any.
      export MONO_GC_PARAMS=nursery-size=1g
      export MONO_CRASH_NOFILE=1 MONO_WINFORMS_XIM_STYLE=disabled
      export ALSOFT_DRIVERS=null LIBGL_ALWAYS_SOFTWARE=1
      rom=$(realpath "$1") movie=$(realpath "$2")
      # A disc needs a sheet that says what is on it. A .bin file alone has one data track.
      if [ "''${rom##*.}" = bin ]; then
        printf 'FILE "%s" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n' "$rom" > "$tmp/game.cue"
        rom="$tmp/game.cue"
      fi
      # Without the version, BizHawk waits forever on a dialog nobody can see.
      config='{"LastWrittenFrom": "${version}"}'
      shift 5
      while [ $# -ge 2 ]; do
        config=$(jq --arg id "$1" --arg file "$(realpath "$2")" \
          '.FirmwareUserSpecifications[$id] = $file' <<< "$config")
        shift 2
      done
      # Without shared memory (MIT-SHM). With it, cairo waits for a message when it has drawn a picture,
      # and sometimes never gets it.
      screen="-screen 0 640x480x24 -nolisten tcp -extension MIT-SHM"
      cd "$tmp/app"
      for _ in 1 2 3; do
        echo "$config" > "$tmp/config.ini"; rm -f "$ACE_PROGRESS" "$ACE_OUT"
        status=0
        ace-run-unless-stalled "$ACE_PROGRESS" \
            xvfb-run -a -s "$screen" mono EmuHawk.exe --gdi --chromeless \
            --config="$tmp/config.ini" --lua=${../host/bizhawk_check.lua} \
            --movie="$movie" "$rom" > "$tmp/log" 2>&1 || status=$?
        if [ "$status" = 0 ] && [ -s "$ACE_OUT" ]; then
          cat "$ACE_OUT"
          exit 0
        fi
        echo "BizHawk failed: exit code $status after about $(( $(cat "$ACE_PROGRESS" 2> /dev/null | wc -c) * 10 )) frames" >&2
      done
      tail -n 40 "$tmp/log" >&2
      exit 1
    '';
  };
}
