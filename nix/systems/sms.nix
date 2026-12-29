{ pkgs, ... }:
{
  environment.systemPackages = [ pkgs.sjasmplus ];
  environment.etc."ace/docs/sms.md".source = ../../docs/systems/sms.md;
}
