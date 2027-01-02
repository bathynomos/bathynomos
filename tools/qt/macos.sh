#!/usr/bin/env bash
# Puts Qt for macOS, built by the Qt Company for both kinds of processors, in a folder that does
# not exist yet: what windows.sh does for Windows.
#
#     tools/qt/macos.sh <folder>
set -euo pipefail

folder=$1
version=6.12.1-0-202611180803
system=MacOS-MacOS_26-Clang-MacOS-MacOS_26-X86_64-ARM64
source=https://download.qt.io/online/qtsdkrepository/mac_x64/desktop/qt6_6121/qt6_6121

mkdir "$folder"
while read -r package module digest; do
    archive=$folder/$module.7z
    curl --fail --silent --show-error --location --retry 5 \
        --output "$archive" "$source/$package/$version$module-$system.7z"
    echo "$digest  $archive" | shasum --algorithm 256 --check
    # The tar of macOS reads these archives too.
    tar -xf "$archive" -C "$folder"
    rm "$archive"
done <<'MODULES'
qt.qt6.6121.clang_64 qtbase e62976c77ce878b1aa04eac204a5e77eafe08cba7aae7fbf545f00b7df12978c
qt.qt6.6121.clang_64 qtdeclarative 08f53c1a370e2f86f9bc5f7c6b4987b385069f1573fc20555208b54040415106
qt.qt6.6121.clang_64 qtsvg ea786535052c13deea2a54124572df363a5c29d4de0908995f13ce2130df3860
qt.qt6.6121.clang_64 qttools 779177796274ab02f296dfed1b79bb1cb78ef6e678ba156c04b6bf48673f4bec
qt.qt6.6121.addons.qtimageformats.clang_64 qtimageformats 3fb74cea5f8105f023082ddc0e4b62e6be5225cc431eab5a0c224f5a061cabd4
MODULES

# Its tools look for the rest from where they are, not where Qt was built.
printf '[Paths]\nPrefix=..\n' > "$folder/bin/qt.conf"
