# Change only the Legion's virtual targets. Do not stop a target directly:
# InputPlumber 0.78 leaves a dangling D-Bus path when doing so.
set -eu
service=org.shadowblip.InputPlumber
iface=org.shadowblip.Input.CompositeDevice
marker="${APP_RUNTIME_DIR:-$XDG_RUNTIME_DIR/legion-desktop-input}/added-elite"
mkdir -p "$(dirname "$marker")"
for device in $(busctl --system --list tree "$service" | grep '/CompositeDevice[0-9]*$'); do
    [[ $(busctl get-property "$service" "$device" "$iface" Name) == 's "Lenovo Legion Go 2"' ]] || continue
    paths=$(busctl get-property "$service" "$device" "$iface" TargetDevices)
    targets=()
    found=false
    # busctl prints the array signature, length and quoted object paths.
    read -r -a fields <<< "$paths"
    for path in "${fields[@]:2}"; do
        path=${path//\"/}
        type=$(busctl get-property "$service" "$path" org.shadowblip.Input.Target DeviceType)
        type=$(cut -d'"' -f2 <<< "$type")
        if [[ $type == xbox-elite ]]; then
            found=true
        else
            targets+=("$type")
        fi
    done
    if [[ $1 == start ]]; then
        $found && exit 0
        (( ${#targets[@]} )) || exit 1
        targets+=(xbox-elite)
        echo "$device" > "$marker"
    else
        [[ -f $marker && $(<"$marker") == "$device" ]] || exit 0
        if ! $found; then rm -f "$marker"; exit 0; fi
    fi
    busctl call "$service" "$device" "$iface" SetTargetDevices as "${#targets[@]}" "${targets[@]}"
    if [[ $1 == stop ]]; then rm -f "$marker"; fi
    exit 0
done
[[ $1 == stop ]]
