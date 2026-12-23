{ pkgs, ... }:
{
  environment.systemPackages = [ pkgs.rgbds ];
  environment.etc."ace/docs/gameboy.md".source = ../../docs/systems/gameboy.md;
}
