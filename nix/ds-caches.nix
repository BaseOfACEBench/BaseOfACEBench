# A melonDS that emulates the ARM9's caches, to warn about solves that a real console may not run.
#
# This is an unfinished contribution to melonDS from 2024. Releases only emulate the caches' timing.
# The patch adds the "coherent" replay to compare with, and fixes a loop that ran past an array.
{ pkgs }:
pkgs.stdenv.mkDerivation {
  pname = "ds-caches";
  version = "0-unstable-2024-02-13";
  src = ../host/ds_caches;
  melonds = pkgs.applyPatches {
    src = pkgs.fetchFromGitHub { # https://github.com/melonDS-emu/melonDS/pull/1955
      owner = "melonDS-emu";
      repo = "melonDS";
      rev = "9ad2ff3675087faf1b1afea54d06d8a2a3ad6144";
      hash = "sha256-5oZWvjH/sG8AwkLiSLAuFazt3K0oRiVvz+c+cmXpEx8=";
    };
    patches = [ ./melonds-caches.patch ];
  };
  nativeBuildInputs = [ pkgs.cmake ];
  preConfigure = "cmakeFlagsArray+=(-DMELONDS=$melonds)";
  meta.mainProgram = "ds-caches";
}
