#!/bin/sh
# Builds what the firmware of a Chromebook starts, and installs it into the
# image: one U-Boot (GPL-2.0) for each family of processors, with the device
# trees of its machines, in the format of a ChromeOS kernel (ADR 0082, 0097).
# Called by third-party.sh.
#
# The firmware picks the device tree of the machine, completes it, and passes it
# on with the U-Boot of its family, which looks for BathynomOS's boot loader on a USB
# drive, then on the internal storage.
#
# The patches are dropped once a release of U-Boot includes them.
#
# The sources come from their repositories at build time, checked by their commit
# hashes.
set -eu

chromebook="$SRCDIR/image/arm64/chromebook"
work="$BUILDDIR/chromebook"
rm -rf "$work"
mkdir -p "$work"

"$SRCDIR/image/arm64/fetch-u-boot.sh" "$work/u-boot"

vboot=0fe62e79b8dd1f0154c743e3dc8c8cc137043524
git init --quiet "$work/vboot"
git -C "$work/vboot" fetch --quiet --depth 1 \
    https://chromium.googlesource.com/chromiumos/platform/vboot_reference "$vboot"
git -C "$work/vboot" checkout --quiet FETCH_HEAD
test "$(git -C "$work/vboot" rev-parse HEAD)" = "$vboot"

# Builds the U-Boot of the family $1 from the configuration $2, and the device
# trees whose path starts with $3. U-Boot reads a file at the address $4 before it
# starts it, or finds a place itself. Each family has its own sources: the notices
# are read from what the build leaves there.
build_family() {
    source="$work/$1"
    cp --recursive "$work/u-boot" "$source"
    cd "$source"
    git apply "$chromebook"/patches/*.patch
    cp "$chromebook/u-boot.config" board/bathynomos.config
    cp "$chromebook/u-boot.env" board/bathynomos.env
    if [ -n "$4" ]; then
        echo "kernel_addr_r=$4" >> board/bathynomos.env
    fi
    trees=
    for tree in dts/upstream/src/arm64/"$3"*.dts; do
        tree="${tree#dts/upstream/src/arm64/}"
        tree="${tree%.dts}"
        trees="$trees $tree"
    done
    make "$2_defconfig" bathynomos-common.config bathynomos.config
    make --jobs "$(nproc)" DEVICE_TREE="$tree" CONFIG_OF_LIST="$trees" \
        u-boot-nodtb.bin dtbs tools

    mkdir -p "$work/families/$1"
    cp u-boot-nodtb.bin dts/upstream/src/arm64/"$3"*.dtb "$work/families/$1"
    "$XTASK" licenses u-boot --source "$source" --trees "${3#*/}" \
        --machines "chromebook-$1" --destdir "$DESTDIR"
}

build_family sc7180 qcom qcom/sc7180-trogdor- ''
build_family rk3399 chromebook_rk3399 rockchip/rk3399-gru- 0x02000000
build_family mt8183 chromebook_mt8183 mediatek/mt8183-kukui- 0x44000000

"$XTASK" chromebook-fit --families "$work/families" --output "$work/u-boot.its"
# mkimage calls the compiler of device trees, which U-Boot builds for itself.
PATH="$work/sc7180/scripts/dtc:$PATH" "$work/sc7180/tools/mkimage" -f "$work/u-boot.its" "$work/u-boot.fit"

cd "$work/vboot"
# Its warnings are errors by default, and it calls functions that OpenSSL 3 deprecates.
make --jobs "$(nproc)" USE_FLASHROM=0 WERROR= futil
# The keys are public: in developer mode, the only one that starts BathynomOS, the
# firmware accepts any.
keys=tests/devkeys
kernel="$work/chromebook.kernel"
echo > "$work/command-line"
# A boot loader of the format, which only x86 machines run.
head --bytes 512 /dev/zero > "$work/stub"
build/futility/futility vbutil_kernel --pack "$kernel" --version 1 --arch aarch64 \
    --keyblock "$keys/kernel.keyblock" --signprivate "$keys/kernel_data_key.vbprivk" \
    --vmlinuz "$work/u-boot.fit" --config "$work/command-line" --bootloader "$work/stub"
build/futility/futility vbutil_kernel --verify "$kernel" --signpubkey "$keys/kernel_subkey.vbpubk"

usr="$DESTDIR/usr"
install -D --mode=0644 "$kernel" "$usr/lib/bathynomos/chromebook.kernel"
install -D --mode=0644 "$SRCDIR/image/mkosi.conf.d/arm64/mkosi.repart/05-chromebook.conf" \
    "$usr/lib/bathynomos/install.repart.d/05-chromebook.conf"
