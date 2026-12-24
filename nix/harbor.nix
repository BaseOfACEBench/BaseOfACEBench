# Running tasks in Harbor (https://harborframework.com): container images with the same
# tools as the agent VMs, and a command that turns a task into a Harbor task.
{ pkgs, ace, toolsFor, consoles }:
let
  inherit (pkgs) lib;

  users = pkgs.runCommand "ace-users" { } ''
    mkdir -p $out/etc
    printf 'root:x:0:0::/root:/bin/sh\nagent:x:1000:100::/home/agent:/bin/bash\n' > $out/etc/passwd
    printf 'root:x:0:\nusers:x:100:\n' > $out/etc/group
  '';

  image = name: contents: env: setup: pkgs.dockerTools.streamLayeredImage {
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
  };

  # Waits for one job from the grader, runs it, and exits. See harbor/tests/docker-compose.yaml.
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
      for _ in $(seq 60); do [ -S /run/ace/solver.sock ] && break; sleep 1; done
      { base64 -w0 <<< "$job"; echo; cat; } | socat -t 86400 - UNIX-CONNECT:/run/ace/solver.sock
    '';
  };

  docs = c: pkgs.runCommand "ace-docs-${c}" { } ''
    mkdir -p $out/etc/ace/docs
    cp ${../docs/systems}/${c}.md $out/etc/ace/docs/
    cp ${../docs/grading.md} $out/etc/ace/docs/grading.md
  '';

  images = lib.genAttrs consoles (c:
    image "agent-${c}" [ (toolsFor c) (docs c) solver ] (ace.env // { ACEKIT_DISPOSABLE = "1"; }) "")
  // {
    verifier = image "verifier" [ ace.acekit pkgs.bashInteractive pkgs.coreutils pkgs.gnutar pkgs.gzip pkgs.findutils pkgs.gnugrep pkgs.jq ] {
      ACE_LOCAL_VMS = "${pkgs.linkFarm "ace-solver-clients" (lib.genAttrs consoles (_: lib.getExe launcher))}";
    } "ln -s tests/task task";
  };
in
{
  export = pkgs.writeShellApplication {
    name = "ace-harbor-export";
    runtimeEnv = {
      ACE_HARBOR_TEMPLATES = "${../harbor}";
      ACE_HARBOR_IMAGES = pkgs.writeText "images.json" (builtins.toJSON (lib.mapAttrs (_: i: "${i.imageName}:${i.imageTag}=${i}") images));
    };
    text = ''exec ${lib.getExe pkgs.python3} ${../host/harbor_export.py} "$@"'';
  };
}
