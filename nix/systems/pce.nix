{ pkgs, ... }:
{
  environment.systemPackages = [ pkgs.cc65 ];
  environment.etc."ace/docs/pce.md".source = ../../docs/systems/pce.md;
}
