# Exercise the helper without contacting a running system bus.
set -eu
export APP_RUNTIME_DIR
APP_RUNTIME_DIR=$(mktemp -d)
device=/org/shadowblip/InputPlumber/CompositeDevice3
changes="$APP_RUNTIME_DIR/changes"
busctl() {
    case "$1:${5:-}" in
        --system:*) echo "$device" ;;
        get-property:Name) echo 's "Lenovo Legion Go 2"' ;;
        get-property:TargetDevices) echo "$paths" ;;
        get-property:DeviceType) printf 's "%s"\n' "${3#/}" ;;
        call:SetTargetDevices) echo "${*:7}" >> "$changes" ;;
        *) exit 1 ;;
    esac
}
run() ( source "$helper" "$1" )
helper=$1
paths='as 2 "/deck-uhid" "/xbox-elite"'
run start
run stop
test ! -e "$changes"
paths='as 2 "/deck-uhid" "/mouse"'
run start
paths='as 4 "/deck-uhid" "/mouse" "/xbox-elite" "/keyboard"'
run start
run stop
run stop
test "$(cat "$changes")" = $'3 deck-uhid mouse xbox-elite\n3 deck-uhid mouse keyboard'
