{ pkgs, ... }:
{
  environment.systemPackages = [ (import ../sh-binutils.nix { inherit pkgs; }) ];
  environment.etc."ace/docs/saturn.md".source = ../../docs/systems/saturn.md;
}
