# The grader, in Rust: the `acekit` command, and the module that the Python package wraps.
{ pkgs, python }:
pkgs.rustPlatform.buildRustPackage {
  pname = "acekit-kit";
  version = "0.1.0";
  src = pkgs.lib.fileset.toSource {
    root = ../kit;
    fileset = pkgs.lib.fileset.unions [
      ../kit/Cargo.toml ../kit/Cargo.lock ../kit/src ../kit/python/Cargo.toml ../kit/python/src
    ];
  };
  cargoLock.lockFile = ../kit/Cargo.lock;
  cargoBuildFlags = [ "--workspace" ];
  nativeBuildInputs = [ python pkgs.clippy ];
  env.PYO3_BUILD_EXTENSION_MODULE = "1";
  # What needs the emulators is tested in nix/checks.nix.
  checkPhase = ''
    export ACEKIT_FONTS=${pkgs.dejavu_fonts}/share/fonts/truetype
    cargo clippy --offline --release --workspace --all-targets -- -D warnings
    cargo test --offline --release
  '';
  outputs = [ "out" "module" ];
  postInstall = ''
    mkdir $module
    mv $out/lib/lib_native.so $module/_native.so
    rmdir $out/lib
  '';
  meta.mainProgram = "acekit";
}
