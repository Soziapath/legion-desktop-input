{ self }:
{ config, lib, pkgs, ... }:

let
  cfg = config.services.legion-desktop-input;
  settingsFile = pkgs.writeText "legion-desktop-input.json" (builtins.toJSON cfg.settings);
  command = lib.getExe' cfg.package "legion-desktop-input"
    + lib.optionalString (cfg.settings != { }) " --config ${settingsFile}";
in
{
  options.services.legion-desktop-input = {
    enable = lib.mkEnableOption ''
      Legion Go desktop input for Niri. The host must provide udev permissions
      for the controller's hidraw interface and /dev/uinput
    '';

    package = lib.mkPackageOption self.packages.${pkgs.stdenv.hostPlatform.system} "default" { };

    settings = lib.mkOption {
      type = (pkgs.formats.json { }).type;
      default = { };
      description = ''
        JSON overrides for the built-in controller mappings and daemon settings.
        An empty set leaves configuration file discovery to the daemon.
        These settings are stored in the publicly readable Nix store.
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    systemd.user.services.legion-desktop-input = {
      Unit = {
        Description = "Legion Go desktop input for Niri";
        After = [ "niri.service" ];
        BindsTo = [ "niri.service" ];
      };

      Service = {
        ExecStart = command;
        Restart = "on-failure";
        RestartSec = "2s";
        UMask = "0077";
      };

      Install.WantedBy = [ "niri.service" ];
    };
  };
}
