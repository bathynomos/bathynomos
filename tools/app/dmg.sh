#!/usr/bin/env bash
# Puts the app for macOS, with all that it holds, in the disk image that a player downloads:
#
#     tools/app/dmg.sh <BathynomOS.app> <file.dmg>
set -euo pipefail

app=$1
image=$2

# A Mac with an Apple processor starts no program without a signature. This one names nobody, and
# covers what the app holds, so nothing may change after it.
codesign --force --deep --sign - "$app"
codesign --verify --deep --strict "$app"

folder=$(mktemp -d)
trap 'rm -r "$folder"' EXIT
cp -R "$app" "$folder"
# Where the player drags the app to.
ln -s /Applications "$folder/Applications"
hdiutil create -volname BathynomOS -srcfolder "$folder" -format ULMO "$image"
