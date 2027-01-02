#!/usr/bin/env bash
# Puts the app for macOS in a folder BathynomOS.app that does not exist yet, for both kinds of
# processors, with the parts of Qt that it uses:
#
#     tools/app/macos.sh <folder of the build, with one for each target> <BathynomOS.app>
#
# qmake and macdeployqt, in PATH, say where Qt is.
set -euo pipefail

built=$1
app=$2

companion=$(dirname "$0")/../../app/bathynomos-companion
resources=$app/Contents/Resources
mkdir -p "$app/Contents/MacOS" "$resources/licenses/qt"
cp "$companion/assets/app/Info.plist" "$app/Contents"
cp "$companion/assets/app/bathynomos-companion.icns" "$resources"
for program in bathynomos-companion bathynomos-prepare-disc; do
    lipo -create -output "$app/Contents/MacOS/$program" \
        "$built/aarch64-apple-darwin/release/$program" "$built/x86_64-apple-darwin/release/$program"
done

# The style of macOS has pictures in WebP, which qtimageformats reads.
macdeployqt "$app" -qmldir="$companion/qml" -no-codesign

qt=$(qmake -query QT_INSTALL_PREFIX)
for module in qtbase qtdeclarative qtsvg qtimageformats; do
    cp "$qt/sbom/$module-"*[0-9].spdx "$resources/licenses/qt/$module.spdx"
done
