# Running tasks in Harbor (https://harborframework.com): container images with the same
# tools as the agent VMs, and a command that turns a task into a Harbor task.
{ pkgs, ace, host, toolsFor, nixpkgsSource, consoles }:
let
  inherit (pkgs) lib;

  users = pkgs.runCommand "ace-users" { } ''
    mkdir -p $out/etc
    printf 'root:x:0:0::/root:/bin/sh\nagent:x:1000:100::/home/agent:/bin/bash\n' > $out/etc/passwd
    # Nix runs builds as these.
    for i in $(seq 8); do echo "nixbld$i:x:$((30000 + i)):30000::/var/empty:/bin/sh" >> $out/etc/passwd; done
    printf 'root:x:0:\nusers:x:100:\nnixbld:x:30000:%s\n' "$(seq -s, -f nixbld%g 8)" > $out/etc/group
  '';

  image = name: contents: env: setup: extra: pkgs.dockerTools.streamLayeredImage (lib.recursiveUpdate {
    name = "localhost/ace-${name}";
    contents = contents ++ [ users pkgs.dockerTools.binSh pkgs.dockerTools.usrBinEnv ];
    # The folder for the solver's socket gives its owner to the volume mounted there.
    fakeRootCommands = ''
      mkdir -p tmp root home/agent run/ace
      chmod 1777 tmp
      chown 1000:100 home/agent run/ace
      ${setup}
    '';
    config.Env = lib.mapAttrsToList (k: v: "${k}=${v}") ({ PATH = "/bin"; HOME = "/home/agent"; } // env);
  } extra);

  # Waits for one job from the grader, runs it, and exits. See harbor/template/tests/docker-compose.yaml.
  solver = pkgs.writeShellApplication {
    name = "ace-solver";
    runtimeInputs = [ pkgs.socat ];
    text = ''
      exec socat -t 86400 UNIX-LISTEN:/run/ace/solver.sock,mode=666 \
        EXEC:"${pkgs.writeShellScript "ace-solver-job" ''read -r job; exec bash -c "$(base64 -d <<< "$job")"''}"
    '';
  };

  # Stands in for the VM launcher: sends the job and its input to the solver.
  launcher = pkgs.writeShellApplication {
    name = "ace-solver-client";
    runtimeInputs = [ pkgs.socat pkgs.coreutils ];
    text = ''
      job="''${!#}"
      for _ in $(seq 600); do [ -S /run/ace/solver.sock ] && break; sleep 1; done
      { base64 -w0 <<< "$job"; echo; cat; } | socat -t 86400 - UNIX-CONNECT:/run/ace/solver.sock
    '';
  };

  docs = c: pkgs.runCommand "ace-docs-${c}" { } ''
    mkdir -p $out/etc/ace/docs
    cp ${../docs/systems}/${c}.md $out/etc/ace/docs/
    cp ${../docs/grading.md} $out/etc/ace/docs/grading.md
  '';

  # Nix for the agent, with the package proxy as its only source.
  packageProxy = "127.0.0.1:18080";
  nixSetup = env: pkgs.runCommand "ace-nix-setup" { } ''
    mkdir -p $out/etc/nix $out/etc/ace
    cat > $out/etc/nix/nix.conf <<EOF
    experimental-features = nix-command flakes
    flake-registry =
    substituters = http://${packageProxy}
    build-users-group = nixbld
    # The container is the sandbox, and can't make another inside.
    sandbox = false
    EOF
    echo '${builtins.toJSON {
      version = 2;
      flakes = [ { exact = true; from = { id = "nixpkgs"; type = "indirect"; }; to = { type = "path"; path = "${nixpkgsSource}"; }; } ];
    }}' > $out/etc/nix/registry.json
    # Makes Nix's database list what only the image's settings mention.
    echo "${toString (lib.attrValues env)} ${entry}" > $out/etc/ace/keep
  '';

  # Runs first in the agent's container. The solver's isn't root and has no proxy.
  entry = pkgs.writeShellScript "ace-entry" ''
    if [ "$(id -u)" = 0 ] && [ -d /run/ace-cache ]; then
      ${lib.getExe pkgs.socat} TCP-LISTEN:${lib.last (lib.splitString ":" packageProxy)},bind=127.0.0.1,reuseaddr,fork \
        UNIX-CONNECT:/run/ace-cache/proxy.sock > /dev/null 2>&1 &
      env -u NIX_REMOTE ${pkgs.nix}/bin/nix-daemon > /var/log/nix-daemon.log 2>&1 &
    fi
    exec "$@"
  '';

  agentEnv = ace.env // { ACEKIT_DISPOSABLE = "1"; NIX_REMOTE = "daemon"; NIX_PATH = "nixpkgs=flake:nixpkgs"; };

  images = lib.genAttrs consoles (c:
    image "agent-${c}" [ (toolsFor c) (docs c) solver (nixSetup agentEnv) ] agentEnv "mkdir -p var/log var/empty" {
      includeNixDB = true;
      config.Entrypoint = [ entry ];
    })
  // {
    verifier = image "verifier" [ ace.acekit pkgs.bashInteractive pkgs.coreutils pkgs.gnutar pkgs.gzip pkgs.findutils pkgs.gnugrep pkgs.jq ] {
      ACE_LOCAL_VMS = "${pkgs.linkFarm "ace-solver-clients" (lib.genAttrs consoles (_: lib.getExe launcher))}";
    } "ln -s tests/task task" { };
    proxy = image "proxy" [ host.cache-proxy pkgs.coreutils ] {
      SSL_CERT_FILE = "${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt";
    } "mkdir -p log run/ace-cache" {
      config.Cmd = [ (lib.getExe host.cache-proxy) "--socket" "/run/ace-cache/proxy.sock"
        "--store-paths" host.storePaths "--log" "/log/network.jsonl" ];
    };
  };
in
{
  export = pkgs.writeShellApplication {
    name = "ace-harbor-export";
    runtimeEnv = {
      ACE_HARBOR_TEMPLATES = "${../harbor/template}";
      ACE_HARBOR_IMAGES = pkgs.writeText "images.json" (builtins.toJSON (lib.mapAttrs (_: i: "${i.imageName}:${i.imageTag}=${i}") images));
    };
    text = ''exec ${lib.getExe pkgs.python3} ${../harbor/export.py} "$@"'';
  };
}
