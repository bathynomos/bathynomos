#!/bin/bash
# Builds the libretro cores (ADR 0022), InputPlumber and Qt Qml from their pinned
# sources, and installs them into the image, with Proton on x86-64 and what starts
# the machines on ARM. Called by mkosi.build.chroot.
#
# Each build but ARM's stays in the build directory and is made again only when
# its own sources change, or what they are all built with: the date of the packages,
# which also fixes the version of every library, and the build packages of mkosi.conf.
set -euo pipefail

cd "$SRCDIR"
toolchain=$(sed -n -e '/^\[Distribution\]$/,/^\[/p' -e '/^BuildPackages=$/,/^[^ ]/p' \
    image/mkosi.conf "image/mkosi.conf.d/$ARCHITECTURE/mkosi.conf" | grep -v '^ *#')
if [[ $toolchain != *Snapshot=*BuildPackages=* ]]; then
    echo "no snapshot or build packages in image/mkosi.conf" >&2
    exit 1
fi

cargo build --locked --target-dir "$BUILDDIR/target" --package xtask
export XTASK="$BUILDDIR/target/debug/xtask"
"$XTASK" cores build --toolchain "$toolchain" --destdir "$DESTDIR" --build-dir "$BUILDDIR/cores"

# Installs what image/$1/build.sh makes, built again only when it changes, or the files
# that follow.
install_built() {
    local name=$1 hash built work
    hash=$({
        echo "$toolchain"
        find "image/$name" image/third-party.sh "${@:2}" -type f -exec sha256sum {} + | LC_ALL=C sort
    } | sha256sum | cut -d ' ' -f 1)
    built="$BUILDDIR/$name/$hash"

    if [ ! -d "$built" ]; then
        rm -rf "${BUILDDIR:?}/$name"
        work="$BUILDDIR/$name/work"
        mkdir -p "$work/root"
        BUILDDIR="$work" DESTDIR="$work/root" "image/$name/build.sh"
        # Renamed once complete, so that an interrupted build is not taken for a finished one.
        mv "$work/root" "$built"
        rm -rf "$work"
    fi

    cp -a "$built/." "$DESTDIR/"
}
install_built inputplumber rust-toolchain.toml xtask/src/licenses system/bathynomos-components
install_built qt

# Windows games need an x86-64 processor (ADR 0050).
case $ARCHITECTURE in
    x86-64) image/proton/install.sh ;;
    arm64)
        image/arm64/chromebook/build.sh
        image/arm64/sound-profiles.sh
        image/arm64/raspberry-pi/build.sh
        image/arm64/rmtfs.sh
        ;;
esac
