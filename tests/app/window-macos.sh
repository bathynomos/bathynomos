#!/usr/bin/env bash
# What window.ps1 does, for the app for macOS:
#
#     tests/app/window-macos.sh <bathynomos-companion> <picture.png> [<command that starts it>]
set -euo pipefail

app=$1
picture=$2
shift 2

work=$(mktemp -d)
mkfile -n 4m "$work/Tidewater.gba"
QT_FORCE_STDERR_LOGGING=1 env "$@" "$app" "$work" 2> "$work/messages" &
process=$!
trap 'kill "$process" 2> /dev/null || true; rm -r "$work"' EXIT

# The windows on the screen that the app has, without those of its menus.
windows() {
    osascript -l JavaScript - "$process" <<'SCRIPT'
ObjC.import("CoreGraphics");
function run([process]) {
    const windows = $.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly, $.kCGNullWindowID);
    return ObjC.deepUnwrap(ObjC.castRefToObject(windows))
        .filter((window) => window.kCGWindowOwnerPID == process && window.kCGWindowLayer === 0).length;
}
SCRIPT
}
shown=false
for _ in {1..60}; do
    if [ "$(windows)" != 0 ]; then
        shown=true
        break
    fi
    sleep 1
done
# The first picture of the window, with the game.
sleep 5
screencapture -x "$picture"
cat "$work/messages"
if [ "$shown" = false ]; then
    echo 'the app has no window' >&2
    exit 1
fi
kill -0 "$process"
if grep -q -E 'qrc:|ERROR|WARN' "$work/messages"; then
    echo 'the app said that something is wrong' >&2
    exit 1
fi
