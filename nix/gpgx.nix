# BizHawk's Genesis Plus GX core, built from source with a patch. For the Master System and Game Gear, it reports what
# the Z80 does, which is the main processor there. For the Sega CD, it reports only the first of its two 68000s, where
# BizHawk's build mixes them up. The Genesis uses BizHawk's own build.
#
# It runs inside Waterbox: see bsnes.nix, which has the toolchain.
{ pkgs, toolchain, llvm-project }:
let
  version = "2.11.1";

  bizhawk = pkgs.fetchFromGitHub {
    owner = "TASEmulators";
    repo = "BizHawk";
    tag = version;
    sparseCheckout = [ "waterbox/gpgx" ];
    hash = "sha256-BqhH0fM7ADvMENyHUojkfQeFZkEhXfu4MgdzI4yEYRg=";
  };
  genesis-plus-gx = pkgs.fetchFromGitHub { # The version that the BizHawk release names.
    owner = "TASEmulators";
    repo = "Genesis-Plus-GX";
    rev = "051d430d3d1b54625f9900c8f152d7f232e06daf";
    sparseCheckout = [ "core" ];
    hash = "sha256-xQ3cQAggRHrA9VCh3vUKL1X043EvhxwNM+6OOBnPVWI=";
  };
in
pkgs.stdenvNoCC.mkDerivation {
  pname = "bizhawk-gpgx-hooks";
  inherit version;
  src = bizhawk;

  # The patch also changes the emulator itself, so put that in place first.
  prePatch = ''
    rmdir waterbox/gpgx/Genesis-Plus-GX 2> /dev/null || true
    cp -r --no-preserve=mode ${genesis-plus-gx} waterbox/gpgx/Genesis-Plus-GX
  '';
  patches = [ ./gpgx-hooks.patch ];
  patchFlags = [ "-p1" "--binary" ];
  postPatch = ''
    cd waterbox
    rm -rf emulibc libco common.mak linkscript.T
    ln -s ${toolchain}/{emulibc,libco,common.mak,linkscript.T} .
    cd gpgx
  '';

  nativeBuildInputs = [ pkgs.llvmPackages_18.lld ];
  enableParallelBuilding = true;

  # The program holds paths as text, for messages. Nothing opens them.
  installPhase = ''
    runHook preInstall
    install -Dm644 obj/release/gpgx.wbx $out/lib/gpgx.wbx
    ${pkgs.removeReferencesTo}/bin/remove-references-to -t ${toolchain} -t ${llvm-project} $out/lib/gpgx.wbx
    runHook postInstall
  '';
  dontFixup = true;
  allowedReferences = [ ];
}
