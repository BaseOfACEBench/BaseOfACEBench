# BizHawk's bsnes core, built from source with a patch that reports what the SA-1 coprocessor does.
#
# It runs inside Waterbox, so it is a static program with its own C and C++ libraries. BizHawk's
# waterbox/readme.txt has the build steps. BizHawk's own release was built with clang 18.1.3.
{ pkgs }:
let
  version = "2.11.1";
  llvm = pkgs.llvmPackages_18;

  bizhawk = pkgs.fetchFromGitHub {
    owner = "TASEmulators";
    repo = "BizHawk";
    tag = version;
    sparseCheckout = [ "waterbox/bsnescore" "waterbox/emulibc" "waterbox/libco" "waterbox/libcxx" ];
    hash = "sha256-6tsVlnx7j/qOHD1XkQ8arrn4RL0tP80nbvm3mYFZQrg=";
  };

  # These three are the versions that the BizHawk release names.
  musl = pkgs.fetchFromGitHub {
    owner = "nattthebear";
    repo = "musl";
    rev = "2063abc4e16c84218757b1db10d3cdf9f36ef3f8";
    hash = "sha256-R5Gk7TAsfN41yAkfEOICU6ZZnx6VccKVbbMIXIX+4cQ=";
  };
  sameboy = pkgs.fetchFromGitHub { # For the Super Game Boy. The core doesn't build without it.
    owner = "LIJI32";
    repo = "SameBoy";
    rev = "20e5e181223b31fc2464a12351da6526af9bfbdc";
    sparseCheckout = [ "Core" ];
    hash = "sha256-+l+f3eCejHFpCC/gtyeoaeqqj21D8R8/XVzXvSTgg4k=";
  };
  llvm-project = pkgs.fetchFromGitHub { # What libcxx/setup-llvm.sh downloads.
    owner = "llvm";
    repo = "llvm-project";
    tag = "llvmorg-18.1.8";
    sparseCheckout = [ "cmake" "compiler-rt" "libunwind" "libcxx" "libcxxabi" "runtimes" ];
    hash = "sha256-eM/VI4t99oeJTqnfAdvbIgTSjV5VA6dTv0YwMEL4MNQ=";
  };

  # Clang without nixpkgs' wrapper, whose flags are for normal programs.
  clang = pkgs.writeShellScript "clang" ''
    exec ${llvm.clang-unwrapped}/bin/clang -resource-dir ${llvm.clang-unwrapped.lib}/lib/clang/18 "$@"
  '';

  # BizHawk's waterbox folder with everything built that a core needs.
  toolchain = pkgs.stdenvNoCC.mkDerivation {
    pname = "waterbox-toolchain";
    inherit version;
    src = bizhawk;
    nativeBuildInputs = [ llvm.lld llvm.llvm pkgs.cmake pkgs.python3 ];
    dontUseCmakeConfigure = true;
    dontFixup = true;

    # The scripts write their own location into the results, so build in place.
    buildPhase = ''
      runHook preBuild
      export CMAKE_BUILD_PARALLEL_LEVEL=$NIX_BUILD_CORES
      export CC=${clang} AR=llvm-ar RANLIB=llvm-ranlib LLVMDIR=${llvm-project} SYSROOT=$out/sysroot
      cp -r waterbox $out
      cd $out
      rm -r bsnescore

      cp -r ${musl} $NIX_BUILD_TOP/musl
      chmod -R u+w $NIX_BUILD_TOP/musl
      pushd $NIX_BUILD_TOP/musl
      mkdir $SYSROOT
      # It looks for glibc to decide whether to make musl-clang, which is the compiler of all that follows.
      substituteInPlace wbox_configure.sh --replace-fail "./configure " "./configure --enable-wrapper=clang "
      ./wbox_configure.sh
      make -j$NIX_BUILD_CORES
      make install
      popd

      make -C emulibc -j$NIX_BUILD_CORES
      make -C libco -j$NIX_BUILD_CORES

      cp -r libcxx $NIX_BUILD_TOP/libcxx
      rm -r libcxx
      cd $NIX_BUILD_TOP/libcxx
      echo "#!/bin/sh" > setup-llvm.sh # It downloads.
      ./do-everything.sh
      runHook postBuild
    '';
    dontInstall = true;
  };
in
pkgs.stdenvNoCC.mkDerivation {
  pname = "bizhawk-bsnes";
  inherit version;
  src = bizhawk;
  patches = [ ./bsnes-sa1.patch ];

  postPatch = ''
    mkdir -p submodules/sameboy
    ln -s ${sameboy} submodules/sameboy/libsameboy
    cd waterbox
    rm -r emulibc libco common.mak linkscript.T
    ln -s ${toolchain}/{emulibc,libco,common.mak,linkscript.T} .
    cd bsnescore
  '';

  nativeBuildInputs = [ llvm.lld ];
  enableParallelBuilding = true;

  # The program holds two paths as text, for an interpreter and for messages. Nothing opens them.
  installPhase = ''
    runHook preInstall
    install -Dm644 obj/release/bsnes.wbx $out/lib/bsnes.wbx
    ${pkgs.removeReferencesTo}/bin/remove-references-to -t ${toolchain} -t ${llvm-project} $out/lib/bsnes.wbx
    runHook postInstall
  '';
  dontFixup = true;
  allowedReferences = [ ];

  passthru = { inherit toolchain llvm-project; };
}
