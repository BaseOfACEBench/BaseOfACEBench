{ pkgs, ... }:
{
  environment.systemPackages = [ pkgs.cc65 ];
  environment.etc."ace/docs/snes.md".source = ../../docs/systems/snes.md;
}
