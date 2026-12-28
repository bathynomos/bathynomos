#!/bin/sh
# Builds the kernel of the image for PCs: the package of Arch's snapshot, with the series of
# patches beside this file (ADR 0045). Runs on that snapshot, with the packages listed beside
# it, a new directory to work in and the one for the result: build.sh <work> <output>
set -eu

# v7.3.9.arch1-1
commit=51a04726ff8a2de9e8eecdc660177ef23ab1977b

here=$(dirname "$(realpath "$0")")
work=$(realpath "$1")
output=$(realpath "$2")
recipe=$work/linux

git init --quiet "$recipe"
git -C "$recipe" fetch --quiet --depth 1 https://gitlab.archlinux.org/archlinux/packaging/packages/linux.git "$commit"
git -C "$recipe" checkout --quiet FETCH_HEAD

# A new snapshot can bring a security update, which an older kernel would undo.
ours=$(sed --quiet 's/^pkgver=//p' "$recipe/PKGBUILD")-$(sed --quiet 's/^pkgrel=//p' "$recipe/PKGBUILD")
arch=$(pacman --sync --print --print-format %v --nodeps --nodeps linux)
if [ "$ours" != "$arch" ]; then
    echo "the recipe is that of Linux $ours, and the snapshot has $arch" >&2
    exit 1
fi

cp "$here"/patches/*.patch "$recipe"
cat "$here/series.sh" >> "$recipe/PKGBUILD"
SOURCE_DATE_EPOCH=$(git -C "$recipe" log -1 --format=%ct)
export SOURCE_DATE_EPOCH

# makepkg refuses to run as root, which a container builds as.
as_builder=
if [ "$(id --user)" = 0 ]; then
    chown --recursive nobody "$work" "$output"
    as_builder='runuser --user nobody --'
fi
cd "$recipe"
# The recipe has the hash of each file that is signed.
# shellcheck disable=SC2086 # One word per argument, or none.
$as_builder env MAKEFLAGS="--jobs=$(nproc)" PKGDEST="$output" \
    makepkg --nodeps --noconfirm --skippgpcheck
