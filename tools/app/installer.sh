#!/usr/bin/env bash
# Packs the folder of the app for Windows in its installer:
#
#     tools/app/installer.sh <folder> <file>
set -euo pipefail

folder=$(realpath "$1")
file=$(realpath "$2")
here=$(dirname "$0")

# Windows shows it in the list of apps: the day of what it was built from.
version=$(TZ=UTC git -C "$here" show --no-patch --format=%cd --date=format-local:%Y.%-m.%-d)
makensis -V2 -WX -INPUTCHARSET UTF8 \
    "-DFOLDER=$folder" "-DOUTPUT=$file" "-DVERSION=$version" \
    "-DICON=$(realpath "$here/../../app/bathynomos-companion/assets/app/bathynomos-companion.ico")" \
    "$here/installer/installer.nsi"
