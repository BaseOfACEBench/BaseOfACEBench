# Some of BizHawk's cores from Mednafen, built from source with a patch that reports what the CPU does: Nymashock
# (shock) for the PlayStation, TurboNyma (turbo) for the PC Engine, NeoPop (ngp) for the Neo Geo Pocket and Saturnus (ss) for the Saturn.
# BizHawk's builds can't report that.
#
# They run inside Waterbox: see bsnes.nix, which has the toolchain.
{ pkgs, toolchain, llvm-project, core }:
let
  version = "2.11.1";
  name = { shock = "nymashock"; turbo = "turbonyma"; ngp = "ngp"; ss = "saturnus"; }.${core};
  llvm = pkgs.llvmPackages_18;

  bizhawk = pkgs.fetchFromGitHub {
    owner = "TASEmulators";
    repo = "BizHawk";
    tag = version;
    sparseCheckout = [ "waterbox/nyma" ];
    hash = "sha256-N4TCEk7dx2WdewUJvHILlIX/LsgryEeRQ8AzFMHxanI=";
  };
  mednafen = pkgs.fetchFromGitHub { # The version that the BizHawk release names.
    owner = "TASEmulators";
    repo = "mednafen";
    rev = "382ff1b8d293c9a862497706808cbb79b2cecbfb";
    hash = "sha256-235opyvgjYXhLSTmDO65WK9L7JKEXxjeLofPbnHv7DI=";
  };
in
pkgs.stdenvNoCC.mkDerivation {
  pname = "bizhawk-${name}";
  inherit version;
  src = bizhawk;

  # The patch also changes Mednafen, so put that in place first.
  prePatch = ''
    rmdir waterbox/nyma/mednafen 2> /dev/null || true
    cp -r --no-preserve=mode ${mednafen} waterbox/nyma/mednafen
  '';
  patches = [ {
    shock = ./nymashock-hooks.patch;
    turbo = ./turbonyma-hooks.patch;
    ngp = ./ngp-hooks.patch;
    ss = ./saturnus-hooks.patch;
  }.${core} ];
  patchFlags = [ "-p1" "--binary" ];

  # The core needs a zlib in the toolchain's folders, so this uses a copy of them.
  postPatch = ''
    cd waterbox
    rm -rf emulibc libco common.mak linkscript.T
    cp -r --no-preserve=ownership ${toolchain}/{emulibc,libco,common.mak,linkscript.T,sysroot} .
    chmod -R u+w sysroot
    substituteInPlace sysroot/bin/musl-clang --replace-fail ${toolchain} $PWD
    patchShebangs nyma/zlib
    cd nyma
  '';

  nativeBuildInputs = [ llvm.lld llvm.llvm ];
  enableParallelBuilding = true;
  buildPhase = ''
    runHook preBuild
    # zlib's scripts use these names.
    mkdir tools
    ln -s $(command -v llvm-ar) tools/ar
    ln -s $(command -v llvm-ranlib) tools/ranlib
    export PATH=$PWD/tools:$PATH
    (cd zlib; ./configure-for-waterbox; make -j$NIX_BUILD_CORES libz.a; ./install-for-waterbox)
    make -f ${core}.mak -j$NIX_BUILD_CORES
    runHook postBuild
  '';
  # The program holds paths as text, for messages. Nothing opens them.
  installPhase = ''
    runHook preInstall
    install -Dm644 obj/release/${core}.wbx $out/lib/${core}.wbx
    ${pkgs.removeReferencesTo}/bin/remove-references-to -t ${toolchain} -t ${llvm-project} $out/lib/${core}.wbx
    runHook postInstall
  '';
  dontFixup = true;
  allowedReferences = [ ];
}
