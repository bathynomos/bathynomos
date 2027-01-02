#!/usr/bin/env bash
# Adds to the folder of the app the titles of games, the licences of all it holds and where its
# sources are:
#
#     tools/app/texts.sh <Rust target> <folder> <its folder with the programs>
set -euo pipefail

target=$1
folder=$2
programs=$3

here=$(dirname "$0")

"$here/../../image/fetch-catalogs.sh" "$programs/catalog"
cargo xtask licenses app --target "$target" --destdir "$folder/licenses"
sed "s/@COMMIT@/$(git -C "$here" rev-parse HEAD)/" "$here/SOURCES.txt" > "$folder/SOURCES.txt"
