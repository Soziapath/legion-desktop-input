{ self }:
{ config, lib, pkgs, ... }:

let
  cfg = config.services.legion-desktop-input;
  settingsFile = pkgs.writeText "legion-desktop-input.json" (builtins.toJSON cfg.settings);
  command = lib.getExe' cfg.package "legion-desktop-input"
    + lib.optionalString (cfg.settings != { }) " --config ${settingsFile}";
  udevRules = pkgs.writeTextFile {
    name = "legion-desktop-input-udev";
    destination = "/lib/udev/rules.d/70-legion-desktop-input.rules";
    text = ''
      SUBSYSTEM=="hidraw", KERNEL=="hidraw*", SUBSYSTEMS=="usb", ATTRS{idVendor}=="17ef", ATTRS{idProduct}=="6182|61eb", IMPORT{builtin}="usb_id"
      SUBSYSTEM=="hidraw", KERNEL=="hidraw*", ENV{ID_USB_VENDOR_ID}=="17ef", ENV{ID_USB_MODEL_ID}=="6182|61eb", ENV{ID_USB_INTERFACE_NUM}=="02", TAG+="uaccess"
      SUBSYSTEM=="misc", KERNEL=="uinput", TAG+="uaccess"
    '';
  };
in
{
  options.services.legion-desktop-input = {
    enable = lib.mkEnableOption "Legion Go desktop input for Niri";

    enableUserService = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = ''
        Install the Niri user service system-wide. Disable this when using the
        Home Manager module to configure the service for individual users.
      '';
    };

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
    boot.kernelModules = [ "uinput" ];
    services.udev.packages = [ udevRules ];

    systemd.user.services.legion-desktop-input = lib.mkIf cfg.enableUserService {
      description = "Legion Go desktop input for Niri";
      wantedBy = [ "niri.service" ];
      after = [ "niri.service" ];
      bindsTo = [ "niri.service" ];
      enableDefaultPath = false;
      serviceConfig = {
        ExecStart = command;
        Restart = "on-failure";
        RestartSec = "2s";
        UMask = "0077";
      };
    };
  };
}
