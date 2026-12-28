{ pkgs, ... }:
{
  environment.systemPackages = [ pkgs.nasm ];
  environment.etc."ace/docs/wonderswan.md".source = ../../docs/systems/wonderswan.md;
}
