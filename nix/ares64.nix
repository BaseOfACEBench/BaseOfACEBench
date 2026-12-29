# BizHawk's Ares64 core for the Nintendo 64, built from source with a patch that reports what the CPU does. This is
# the version that interprets the CPU's instructions. The other one, which recompiles them, doesn't emulate what the
# CPU's caches hold.
#
# It runs inside Waterbox: see bsnes.nix, which has the toolchain.
{ pkgs, toolchain, llvm-project }:
let
  version = "2.11.1";

  bizhawk = pkgs.fetchFromGitHub {
    owner = "TASEmulators";
    repo = "BizHawk";
    tag = version;
    sparseCheckout = [ "waterbox/ares64" ];
    hash = "sha256-N0ioFQrNIU2q4mhlQKp2DmIMsl0+ZNGOF7lV2nDhXQs=";
  };
  angrylion = pkgs.fetchFromGitHub { # It draws the picture. The version that the BizHawk release names.
    owner = "TASEmulators";
    repo = "angrylion-rdp";
    rev = "84c98515d46f7babbef143e01436905b6265beff";
    hash = "sha256-34SSBcQ1JZPJOZFYQqSKb64cfLCgbC6TAIPOkpF5xC8=";
  };
in
pkgs.stdenvNoCC.mkDerivation {
  pname = "bizhawk-ares64";
  inherit version;
  src = bizhawk;

  patches = [ ./ares64-hooks.patch ];
  patchFlags = [ "-p1" "--binary" ];
  postPatch = ''
    cd waterbox
    rm -rf emulibc libco common.mak linkscript.T
    ln -s ${toolchain}/{emulibc,libco,common.mak,linkscript.T} .
    cd ares64
    rmdir ares/thirdparty/angrylion-rdp 2> /dev/null || true
    ln -s ${angrylion} ares/thirdparty/angrylion-rdp
  '';

  nativeBuildInputs = [ pkgs.llvmPackages_18.lld ];
  enableParallelBuilding = true;
  makeFlags = [ "-f" "interpreter.mak" ];

  # The program holds paths as text, for messages. Nothing opens them.
  installPhase = ''
    runHook preInstall
    install -Dm644 obj/interpreter/release/ares64_interpreter.wbx $out/lib/ares64_interpreter.wbx
    ${pkgs.removeReferencesTo}/bin/remove-references-to -t ${toolchain} -t ${llvm-project} $out/lib/ares64_interpreter.wbx
    runHook postInstall
  '';
  dontFixup = true;
  allowedReferences = [ ];
}
