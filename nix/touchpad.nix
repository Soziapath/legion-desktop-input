{ pkgs, inputplumber }:
# InputPlumber normally seizes the native multitouch device and discards
# its events. Leave that interface to libinput in all controller modes.
pkgs.runCommand "legion-go-2-inputplumber-data" {
  nativeBuildInputs = [ pkgs.yq-go ];
} ''
  mkdir -p "$out"
  cp -r ${inputplumber}/share/inputplumber "$out/"
  chmod -R u+w "$out/inputplumber"
  profile="$out/inputplumber/devices/50-legion_go_2.yaml"
  yq -e '[.source_devices[] | select(.evdev.name == "{*Touchpad}")] | length == 1' "$profile" >/dev/null
  yq -i '
    del(.source_devices[] | select(.evdev.name == "{*Touchpad}")) |
    del(.target_devices[] | select(. == "touchpad"))
  ' "$profile"
''
