{ pkgs, ... }:
{
  environment.systemPackages = [ pkgs.pkgsCross.mips-linux-gnu.buildPackages.binutils-unwrapped ];
  environment.etc."ace/docs/n64.md".source = ../../docs/systems/n64.md;
}
