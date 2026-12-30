# An assembler for the Saturn's processors. The one in nixpkgs is for Linux on the little-endian SH-4, and can't link
# big-endian programs.
{ pkgs }:
pkgs.stdenv.mkDerivation {
  pname = "sh-elf-binutils";
  inherit (pkgs.binutils-unwrapped) version src;
  nativeBuildInputs = [ pkgs.bison pkgs.flex pkgs.perl pkgs.texinfo ];
  buildInputs = [ pkgs.zlib ];
  configureFlags = [
    "--target=sh-elf" "--disable-nls" "--disable-werror" "--with-system-zlib" "--disable-gprofng" "--disable-gdb" "--disable-sim"
  ];
  enableParallelBuilding = true;
  hardeningDisable = [ "format" ];
  postInstall = "rm -r $out/share";
}
