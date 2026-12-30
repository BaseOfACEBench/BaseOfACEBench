{ pkgs, ... }:
{
  environment.systemPackages = [
    pkgs.asl
    # MAME's disassembler, without the libraries for windows and sound that it never uses.
    (pkgs.runCommand "unidasm" { nativeBuildInputs = [ pkgs.patchelf ]; } ''
      install -Dm755 ${pkgs.mame.tools}/bin/.unidasm-wrapped $out/bin/unidasm
      patchelf --remove-needed libSDL3.so.0 --set-rpath ${pkgs.lib.makeLibraryPath (with pkgs; [ expat zlib flac utf8proc stdenv.cc.cc ])} \
        $out/bin/unidasm
      printf '\x06\x07' > code
      $out/bin/unidasm -arch tlcs900 code | grep -w ei
    '')
  ];
  environment.etc."ace/docs/ngpc.md".source = ../../docs/systems/ngpc.md;
}
