# The YouTube uploader. Separate, so that nothing else here has access to accounts. Its tests run it
# against a pretend Google.
{ pkgs }:
pkgs.rustPlatform.buildRustPackage {
  pname = "ace-upload";
  version = "0.1.0";
  src = pkgs.lib.fileset.toSource {
    root = ../upload;
    fileset = pkgs.lib.fileset.unions [ ../upload/Cargo.toml ../upload/Cargo.lock ../upload/src ];
  };
  cargoLock.lockFile = ../upload/Cargo.lock;
  nativeBuildInputs = [ pkgs.pkg-config pkgs.clippy pkgs.makeWrapper ];
  buildInputs = [ pkgs.aws-lc ];
  # The program loads the system's certificates at its start.
  nativeCheckInputs = [ pkgs.cacert ];
  preCheck = "export SSL_CERT_FILE=${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt";
  postCheck = "cargo clippy --offline --release --all-targets -- -D warnings";
  # xdg-open shows the sign-in page.
  postInstall = "wrapProgram $out/bin/ace-upload --suffix PATH : ${pkgs.lib.makeBinPath [ pkgs.xdg-utils ]}";
  meta.mainProgram = "ace-upload";
}
