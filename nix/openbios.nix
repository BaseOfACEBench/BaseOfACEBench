# OpenBIOS, an open replacement for the PlayStation's BIOS (MIT licence). Its fast
# start is no use here: it reads the disc before the drive is ready, and stops.
{ pkgs }:
let
  toolchain = pkgs.pkgsCross.mipsel-linux-gnu.buildPackages;
in
pkgs.runCommand "openbios-0-unstable-2026-12-27"
  {
    src = pkgs.fetchFromGitHub {
      owner = "pcsx-redux";
      repo = "nugget";
      rev = "d48ad31a0aae9c6e95870a0f127490fe79ee5b11";
      hash = "sha256-5Ob6gRqb8kjBAAJlGHJIfcY6As4Flo3yenEE9bHaknk=";
    };
    # Not the wrapped compiler, which insists on a newer MIPS processor.
    nativeBuildInputs = [ toolchain.gcc-unwrapped toolchain.binutils-unwrapped pkgs.gnumake ];
    hardeningDisable = [ "all" ];
  }
  ''
    cp -r --no-preserve=mode $src src
    make -C src/openbios -j$NIX_BUILD_CORES PREFIX=mipsel-unknown-linux-gnu FORMAT=elf32-tradlittlemips \
      ROM_REGION=A OPENBIOS_SHELL=shell all
    test "$(stat -c %s src/openbios/openbios.bin)" -le 524288
    mkdir $out
    cp src/openbios/openbios.bin $out/bios.bin
    truncate -s 524288 $out/bios.bin
    cp src/LICENSE $out
  ''
