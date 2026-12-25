{ pkgs, ... }:
{
  environment.systemPackages = [ pkgs.cc65 ];
  environment.etc."ace/docs/nes.md".source = ../../docs/systems/nes.md;
}
