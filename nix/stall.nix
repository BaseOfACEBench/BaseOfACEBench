# Stops BizHawk when it hangs. Apart from the other host tools, so that a change to those doesn't
# repeat every check that uses BizHawk.
{ pkgs }:
pkgs.rustPlatform.buildRustPackage {
  pname = "ace-run-unless-stalled";
  version = "0.1.0";
  src = pkgs.lib.fileset.toSource {
    root = ../host/stall;
    fileset = pkgs.lib.fileset.unions [ ../host/stall/Cargo.toml ../host/stall/Cargo.lock ../host/stall/src ../host/stall/tests ];
  };
  cargoLock.lockFile = ../host/stall/Cargo.lock;
  nativeBuildInputs = [ pkgs.clippy ];
  postCheck = "cargo clippy --offline --release --all-targets -- -D warnings";
  meta.mainProgram = "ace-run-unless-stalled";
}
