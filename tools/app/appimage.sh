#!/usr/bin/env bash
# Packs the folder of the app for Linux in one file that starts on a double click, an AppImage:
#
#     tools/app/appimage.sh <folder> <file>
set -euo pipefail

folder=$1
file=$2
here=$(dirname "$0")
assets=$here/../../app/bathynomos-companion/assets/app
runtime=https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64

work=$(mktemp --directory)
trap 'rm --recursive "$work"' EXIT
mkdir "$work/app"
cp --recursive "$folder" "$work/app/usr"
cp "$here/AppRun" "$assets"/bathynomos-companion.{desktop,svg} "$work/app"
ln --symbolic bathynomos-companion.svg "$work/app/.DirIcon"

curl --fail --silent --show-error --location --retry 5 --output "$work/runtime" "$runtime"
echo "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  $work/runtime" | sha256sum --check
mksquashfs "$work/app" "$work/image" -root-owned -noappend -comp zstd -quiet
cat "$work/runtime" "$work/image" > "$file"
chmod +x "$file"
