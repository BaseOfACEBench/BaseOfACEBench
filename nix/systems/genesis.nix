{ pkgs, ... }:
{
  # Not the wrapped version, which adds Linux options that a bare 68000 has no use for.
  environment.systemPackages = [ pkgs.pkgsCross.m68k.buildPackages.binutils-unwrapped ];
  environment.etc."ace/docs/genesis.md".source = ../../docs/systems/genesis.md;
}
