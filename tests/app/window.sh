#!/usr/bin/env bash
# What window.ps1 does, for the app for Linux, on the X server that DISPLAY names:
#
#     tests/app/window.sh <AppImage> <picture.png>
set -euo pipefail

app=$1
picture=$2

work=$(mktemp --directory)
truncate --size=4M "$work/Tidewater.gba"
# A server has no FUSE, with which the file opens in place.
APPIMAGE_EXTRACT_AND_RUN=1 setsid "$app" "$work" 2> "$work/messages" &
group=$!
trap 'kill -- "-$group" 2> /dev/null || true; rm --recursive "$work"' EXIT

shown=true
timeout 60 xdotool search --sync --onlyvisible --name '^BathynomOS$' > /dev/null || shown=false
# The first picture of the window, with the game.
sleep 5
import -window root "$picture"
cat "$work/messages"
if [ "$shown" = false ]; then
    echo 'the app has no window' >&2
    exit 1
fi
kill -0 "$group"
if grep --quiet --extended-regexp 'qrc:|ERROR|WARN' "$work/messages"; then
    echo 'the app said that something is wrong' >&2
    exit 1
fi
