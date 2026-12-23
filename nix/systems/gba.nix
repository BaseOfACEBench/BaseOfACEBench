{ pkgs, ... }:
{
  environment.systemPackages = [ pkgs.pkgsCross.arm-embedded.buildPackages.binutils ];
  environment.etc."ace/docs/gba.md".source = ../../docs/systems/gba.md;
}
