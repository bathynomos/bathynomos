#!/bin/sh
# Fetches U-Boot (GPL-2.0) into the new directory $1, from its repository, checked
# by its commit hash, with what every U-Boot of BathynomOS shares: the patches and the
# configuration `bathynomos-common.config` in the directory u-boot, beside this script.
#
# The patches are dropped once a release of U-Boot includes them.
#
# v2027.01-rc5: the first release with the drivers of the Snapdragon 7c is v2027.01.
set -eu

shared=$(dirname "$(realpath "$0")")/u-boot
commit=904d52b8cc8ae5e7983fc2a328a1fde200702c93

git init --quiet "$1"
git -C "$1" fetch --quiet --depth 1 https://github.com/u-boot/u-boot.git "$commit"
git -C "$1" checkout --quiet FETCH_HEAD
test "$(git -C "$1" rev-parse HEAD)" = "$commit"
git -C "$1" apply "$shared"/patches/*.patch
cp "$shared/bathynomos-common.config" "$1/board/"
