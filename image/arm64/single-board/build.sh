#!/bin/sh
# Builds the boot loaders of single-board computers (ADR 0095): Trusted Firmware-A
# (BSD-3-Clause) and U-Boot (GPL-2.0), for the boards of the table `boards`, or for
# those named: build.sh <new directory> [<board>...].
#
# Each is a file <board>.img, to write 32 KiB after the start of a disk, between the
# partition table and the first partition. Their licences are beside them.
#
# XTASK is the program of the repository; CROSS_COMPILE, the prefix of the compiler on
# another processor.
#
# The sources come from their repositories, checked by their commit hashes or their
# SHA-256 sums.
set -eu

test -x "$XTASK"
single_board=$(cd "$(dirname "$0")" && pwd)
mkdir "$1"
out=$(cd "$1" && pwd)
shift
work="$out/work"
mkdir "$work"
compiler=${CROSS_COMPILE:-}
unset CROSS_COMPILE

# The place of a boot loader: from 32 KiB to 1 MiB, where the first partition starts. It
# is filled, and ends with a line that tells the installer that this one is whole
# (bathynomos-boot-loader@.service).
mark='\nbathynomos-boot-loader\n'
size=$((1024 * 1024 - 32 * 1024 - $(printf "$mark" | wc -c)))

if [ $# -gt 0 ]; then
    for board in "$@"; do
        awk -v board="$board" '$1 == board { print; found = 1 } END { exit !found }' \
            "$single_board/boards" || { echo "$board is not in the table" >&2; exit 1; }
    done > "$work/boards"
else
    grep -v '^#' "$single_board/boards" > "$work/boards"
fi

"$single_board/../fetch-u-boot.sh" "$work/u-boot"

# v2.16.0
firmware=87cc230066271910096e025cf07376dba6c361d8
git init --quiet "$work/firmware"
git -C "$work/firmware" fetch --quiet --depth 1 \
    https://github.com/TrustedFirmware-A/trusted-firmware-a.git "$firmware"
git -C "$work/firmware" checkout --quiet FETCH_HEAD
test "$(git -C "$work/firmware" rev-parse HEAD)" = "$firmware"
git -C "$work/firmware" submodule --quiet update --init --depth 1 contrib/dtc
git -C "$work/firmware" apply "$single_board"/patches/*.patch

# The RK3399 has a Cortex-M0 beside its main processors. Clang compiles for it when it
# is called by the name of such a compiler.
mkdir "$work/cortex-m0"
ln -s "$(command -v clang)" "$work/cortex-m0/arm-none-eabi-gcc"
for tool in ar objcopy objdump; do
    ln -s "$(command -v "llvm-$tool")" "$work/cortex-m0/arm-none-eabi-$tool"
done

for processor in $(cut -d ' ' -f 2 "$work/boards" | sort -u); do
    read -r platform memory sum <<ROW
$(awk -v processor="$processor" '$1 == processor { print $2, $3, $4 }' "$single_board/processors")
ROW
    name=${processor#*,}
    case $processor in
        allwinner,*) secure=bl31.bin ;;
        rockchip,*) secure=bl31/bl31.elf ;;
    esac

    make -C "$work/firmware" --jobs "$(nproc)" CC="${compiler}gcc" PLAT="$platform" \
        M0_CROSS_COMPILE="$work/cortex-m0/arm-none-eabi-" bl31
    "$XTASK" licenses trusted-firmware --source "$work/firmware" --platform "$platform" \
        --destdir "$out"

    if [ -n "$memory" ]; then
        rkbin=https://raw.githubusercontent.com/rockchip-linux/rkbin/3e288fe814e059dd06833495f845cab04ac20a5c
        curl --fail --silent --show-error --location --proto '=https' --retry 3 \
            --output "$work/memory.bin" "$rkbin/bin/rk35/$memory" \
            --output "$work/rkbin-license" "$rkbin/LICENSE"
        printf '%s  %s\n' "$sum" "$work/memory.bin" \
            1b3cfbd212ef0e645b34aa6beee07343ce954a4f512338f12317ab297a9c9829 "$work/rkbin-license" \
            | sha256sum --check --strict --quiet
        install -D --mode=0644 "$work/rkbin-license" "$out/usr/share/licenses/rockchip-rkbin/LICENSE"
    fi

    cd "$work/u-boot"
    git clean --quiet -dfx
    cat "$single_board/u-boot.config" "$single_board/${processor%,*}.config" \
        > configs/bathynomos-processor.config
    if [ -f "$single_board/$name.config" ]; then
        cat "$single_board/$name.config" >> configs/bathynomos-processor.config
    fi
    for board in $(awk -v processor="$processor" '$2 == processor { print $1 }' "$work/boards"); do
        read -r config tree <<ROW
$(awk -v board="$board" '$1 == board { print $3, $4 }' "$work/boards")
ROW
        # Linux's device tree of this very board: some configurations have those of several,
        # which do not all fit, and some an older one of U-Boot's own.
        cat configs/bathynomos-processor.config - > configs/bathynomos.config <<TREE
CONFIG_OF_UPSTREAM=y
CONFIG_DEFAULT_DEVICE_TREE="$tree"
CONFIG_OF_LIST="$tree"
TREE
        make "${config}_defconfig" bathynomos.config
        # An option that the board does not allow is dropped without an error.
        if grep '^CONFIG_' configs/bathynomos.config | grep -vxFf .config \
            || sed -n 's/^# \(CONFIG_[A-Z0-9_]*\) is not set$/^\1=/p' configs/bathynomos.config \
                | grep -f - .config; then
            echo "the configuration of $board differs in the options above" >&2
            exit 1
        fi
        make --jobs "$(nproc)" CROSS_COMPILE="$compiler" ROCKCHIP_TPL="$work/memory.bin" \
            BL31="$work/firmware/build/$platform/release/$secure"
        image="$out/$board.img"
        case $processor in
            # Its first place is inside the partition table. The other is at 128 KiB.
            allwinner,*) { head --bytes 96K /dev/zero; cat u-boot-sunxi-with-spl.bin; } > "$image" ;;
            rockchip,*) cp u-boot-rockchip.bin "$image" ;;
        esac
        if [ "$(stat --format %s "$image")" -gt "$size" ]; then
            echo "the boot loader of $board does not fit before the first partition" >&2
            exit 1
        fi
        truncate --size "$size" "$image"
        printf "$mark" >> "$image"
        start=$(sed -n 's/^CONFIG_TEXT_BASE=//p' .config)
        packed=$(sed -n 's/^CONFIG_SYS_LOAD_ADDR=//p' .config)
        if grep -q '^CONFIG_SPL_GZIP=y' .config \
            && [ $((start + $(stat --format %s u-boot-nodtb.bin))) -gt $((packed)) ]; then
            echo "the boot loader of $board is unpacked over itself" >&2
            exit 1
        fi
    done
    "$XTASK" licenses u-boot --source "$work/u-boot" --trees "$name-" --machines "$name" \
        --destdir "$out"
done
rm -r "$work"
