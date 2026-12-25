# Our agent loop, which runs outside the container. Its tests run it against a pretend provider.
{ pkgs }:
pkgs.rustPlatform.buildRustPackage {
  pname = "ace-harness";
  version = "0.2.0";
  src = pkgs.lib.fileset.toSource {
    root = ../harness;
    fileset = pkgs.lib.fileset.unions [ ../harness/Cargo.toml ../harness/Cargo.lock ../harness/src ../harness/tests ];
  };
  cargoLock.lockFile = ../harness/Cargo.lock;
  nativeBuildInputs = [ pkgs.pkg-config pkgs.clippy ];
  buildInputs = [ pkgs.aws-lc ];
  # The program loads the system's certificates at its start.
  nativeCheckInputs = [ pkgs.cacert ];
  preCheck = "export SSL_CERT_FILE=${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt";
  postCheck = "cargo clippy --offline --release --all-targets -- -D warnings";
  meta.mainProgram = "ace-harness";
}
