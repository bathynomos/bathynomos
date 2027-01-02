#!/usr/bin/env bash
# Adds to the folder of the app the titles of games and the licences of all it holds:
#
#     tools/app/texts.sh <Rust target> <folder> <its folder with the programs>
set -euo pipefail

target=$1
folder=$2
programs=$3

"$(dirname "$0")/../../image/fetch-catalogs.sh" "$programs/catalog"
cargo xtask licenses app --target "$target" --destdir "$folder/licenses"
