{ pkgs, ... }:
{
  # ndstool takes a game apart into its programs and files.
  environment.systemPackages = [ pkgs.pkgsCross.arm-embedded.buildPackages.binutils pkgs.ndstool ];
  environment.etc."ace/docs/nds.md".source = ../../docs/systems/nds.md;
}
