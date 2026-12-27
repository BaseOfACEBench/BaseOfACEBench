{ pkgs, ... }:
{
  environment.systemPackages = [ pkgs.pkgsCross.mipsel-linux-gnu.buildPackages.binutils-unwrapped ];
  environment.etc."ace/docs/psx.md".source = ../../docs/systems/psx.md;
}
