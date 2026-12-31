# The local VM launcher and the package proxy.
{ pkgs }:
pkgs.rustPlatform.buildRustPackage {
  pname = "ace-host";
  version = "0.1.0";
  src = pkgs.lib.fileset.toSource {
    root = ../host;
    fileset = pkgs.lib.fileset.unions [ ../host/Cargo.toml ../host/Cargo.lock ../host/src ../host/tests ];
  };
  cargoLock.lockFile = ../host/Cargo.lock;
  nativeBuildInputs = [ pkgs.pkg-config pkgs.clippy ];
  buildInputs = [ pkgs.aws-lc ];
  # The proxy loads the system's certificates at its start.
  nativeCheckInputs = [ pkgs.cacert ];
  preCheck = "export SSL_CERT_FILE=${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt";
  postCheck = "cargo clippy --offline --release --all-targets -- -D warnings";
  meta.mainProgram = "ace-cache-proxy";
}
