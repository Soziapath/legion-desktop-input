# Legion Desktop Input

Use the Legion Go controller as a mouse, keyboard and window manager in Niri. Steam and Gamescope can stay closed. The daemon reads controller reports through hidraw or InputPlumber, creates two uinput devices and sends actions directly to Niri's IPC socket. The daemon never grabs the physical touchpad.

**Hardware status** · Experimental. The default hidraw backend targets the original Legion Go in XInput mode on x86_64 Linux, USB IDs `17ef:6182` and `17ef:61eb`, interface 02. Y1 and Y2 follow [published controller reports](https://www.reddit.com/r/LegionGo/comments/17u5nz4/). The optional InputPlumber backend has been tested on a Legion Go 2 with Jovian and Niri. Physical controls and native touchpad behavior still need hands-on verification.

## Install on NixOS

Add one input to your flake.

```nix
inputs.legion-desktop-input.url = "github:Soziapath/legion-desktop-input";
```

In a NixOS module that receives `inputs` through `specialArgs`, enable the service.

```nix
{ inputs, ... }: {
  imports = [ inputs.legion-desktop-input.nixosModules.default ];
  services.legion-desktop-input.enable = true;
}
```

Rebuild and start a fresh Niri session using `niri.service`. The user service follows Niri and closes its devices on exit. The module loads uinput and grants the active seat access to the matching controller interface and `/dev/uinput`. This lets local active-seat processes inject input. No root daemon, input group membership or Jovian patch changes are required.

For Home Manager, keep the host module enabled with `enableUserService = false;` under the same service options. Import `inputs.legion-desktop-input.homeManagerModules.default` in your home configuration and enable the service there.

Use a recent Niri with the 25.11 IPC actions. Make sure Niri exports `NIRI_SOCKET` to the systemd user manager. Keep HHD, InputPlumber and Steam desktop mappings from also remapping this controller in Niri. This daemon never grabs or unbinds a device. Native touchpad support must already work in the host kernel and libinput.

## Legion Go 2 with InputPlumber

Use the following NixOS settings with the flake module above. This backend
builds from source and leaves the physical controller under InputPlumber.
It needs read access to the virtual gamepad and write access to uinput.
The module skips its hidraw rules in this mode.

```nix
services.legion-desktop-input = {
  enable = true;
  backend = "inputplumber";
  nativeTouchpad = true; # optional, affects all sessions including Gaming Mode
};
```

With Home Manager, set the same backend in both modules. Keep
`nativeTouchpad` and `enableUserService = false;` in NixOS only.

The service finds the Lenovo Legion Go 2 composite device on the system bus.
It adds an Xbox Elite virtual target for desktop use, preserves existing
targets and removes its own target when the service stops. Y1 and Y2 map
to the two left paddles. Use one virtual Elite controller at a time.
The native touchpad option adjusts the packaged InputPlumber device profile
so libinput can handle the physical pad directly. It requires the
`50-legion_go_2.yaml` profile layout used by InputPlumber 0.78.

To inspect an existing virtual target without changing it, run
`nix run .#inputplumber -- --monitor`. The standalone binary does not
manage targets on its own. Run `nix develop -c cargo test --locked --features inputplumber`
to test this backend.

## Controls

| Control | Desktop | Hold Y1 · Windows | Hold Y2 · Workspaces |
| --- | --- | --- | --- |
| Right stick | Pointer | Resize width / height | Pointer |
| Left stick | Scroll both axes | Move column / window | Move window across monitors / workspaces |
| RT / LT / R3 | Left / right / middle click | Same | Same |
| D-pad horizontal | Focus column | Move column | Focus monitor |
| D-pad vertical | Focus window | Move window | Focus workspace |
| A / B | Enter / Escape | Maximize / toggle floating | Fullscreen / close |
| X / Y | Launcher / overview | Cycle widths / center column | Terminal / on-screen keyboard |
| LB / RB | Previous / next workspace | Consume or expel left / right | Move workspace up / down |
| Start | — | — | Confirm return to Gaming Mode |

Release the modifier to leave its layer. Y2 wins if both are held. Changing layers releases synthetic keys and buttons. Release and press a held button again to use it on the new layer.

The defaults use `fuzzel`, `foot`, and `pkill -USR1 -x wvkbd-mobintl` for a running wvkbd instance. Gaming Mode requires `zenity` for confirmation and Jovian's `steamosctl switch-to-game-mode`. Install the commands you use in the session PATH or override their argument arrays. Missing confirmation support cancels the switch.

## Customize

Replace the enable line with a settings block. Unspecified mappings inherit the [defaults](default.json).

```nix
services.legion-desktop-input = {
  enable = true;
  settings = {
    deadzone = 0.2;
    acceleration = 1.6;
    commands.terminal = [ "kitty" ];
    layers.desktop = {
      axes.rx.sensitivity = 900;
      axes.ry.sensitivity = 900;
      buttons.x.command = "launcher";
      combos = [
        { buttons = [ "lb" "rb" ]; binding.action = "ToggleOverview"; }
      ];
    };
    layers.window.axes.rx.repeat_hz = 6;
  };
};
```

Sensitivity is signed units per second at full travel. Acceleration is an exponent applied after the deadzone. Directional axes accept a threshold and repeat rate in Hz. Chords allow 60 ms before firing a single button. Bindings accept a Linux key code, a command name, a Niri action or `disabled = true;`. Keep secrets out of Nix settings.

Without module overrides, the daemon reads `$XDG_CONFIG_HOME/legion-desktop-input/config.json` (default `~/.config/legion-desktop-input/config.json`). Use the same JSON structure as `settings`. Restart the service after changes. Waybar can display the layer with a custom module running `cat "$XDG_RUNTIME_DIR/legion-desktop-input/layer"` every second while connected.

## Verify and develop

```sh
nix run github:Soziapath/legion-desktop-input -- --check
nix run github:Soziapath/legion-desktop-input -- --monitor
systemctl --user status legion-desktop-input
journalctl --user -u legion-desktop-input -b
```

Monitor mode only reads controller reports. Press Y1 and Y2 separately and check the printed button names. Check both trigger values and stick directions before relying on the layout. Use Ctrl+C to exit.

From a checkout, run `nix develop -c cargo test --locked` and `nix flake check`. The default package uses a pinned GitHub release archive after the first release. Use `nix build .#source` to compile locally. Release tags matching the Cargo version (for example `v0.1.0`) build a static musl executable in GitHub Actions, publish the archive and SHA-256 checksum, and update the pin on main if the tagged commit is still current.
