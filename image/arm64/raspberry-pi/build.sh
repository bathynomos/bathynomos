#!/bin/sh
# Builds what a Raspberry Pi 4, 400 or Compute Module 4 starts from the boot
# partition, and installs it into the image: the files of the firmware, and U-Boot
# (GPL-2.0) with the device trees of these machines (ADR 0067). Called by
# third-party.sh.
#
# The sources come from their repositories at build time, checked by their commit
# hash or their SHA-256 sums.
set -eu

raspberry_pi="$SRCDIR/image/arm64/raspberry-pi"
work="$BUILDDIR/raspberry-pi"
rm -rf "$work"
mkdir -p "$work/firmware"

"$SRCDIR/image/arm64/fetch-u-boot.sh" "$work/u-boot"

# 1.20260915. Broadcom's licence: only for these machines, and unmodified.
firmware=https://raw.githubusercontent.com/raspberrypi/firmware/6f0881cba8bea8ec24956a5718714730e9936ec5/boot
for file in start4.elf fixup4.dat LICENCE.broadcom; do
    curl --fail --silent --show-error --location --proto '=https' --retry 3 \
        --output "$work/firmware/$file" "$firmware/$file"
done
(cd "$work/firmware" && sha256sum --check --strict --quiet) <<'SUMS'
560ead37044d849325755d3684ac1f74654b3ce6450604a42df6dd832cda9ede  start4.elf
d181d5055daebac22513d6904fa9ce21d1e99b852cc391af095ade6f0b45c400  fixup4.dat
c7283ff51f863d93a275c66e3b4cb08021a5dd4d8c1e7acc47d872fbe52d3d6b  LICENCE.broadcom
SUMS

cd "$work/u-boot"
cp "$raspberry_pi/u-boot.config" board/raspberrypi/rpi/bathynomos.config
cp "$raspberry_pi/u-boot.env" board/raspberrypi/rpi/bathynomos.env
make rpi_arm64_defconfig bathynomos-common.config bathynomos.config
make --jobs "$(nproc)" u-boot.bin dtbs DEVICE_TREE=broadcom/bcm2711-rpi-4-b

usr="$DESTDIR/usr"
boot="$usr/lib/bathynomos/raspberry-pi"
install -D --mode=0644 --target-directory="$boot" "$raspberry_pi/config.txt" u-boot.bin \
    "$work/firmware/start4.elf" "$work/firmware/fixup4.dat" \
    dts/upstream/src/arm64/broadcom/bcm2711-rpi-*.dtb
install -D --mode=0644 "$SRCDIR/image/mkosi.conf.d/arm64/mkosi.repart/00-esp.conf.d/raspberry-pi.conf" \
    "$usr/lib/bathynomos/install.repart.d/00-esp.conf.d/raspberry-pi.conf"
install -D --mode=0644 "$work/firmware/LICENCE.broadcom" \
    "$usr/share/licenses/raspberrypi-firmware/LICENCE.broadcom"
"$XTASK" licenses u-boot --source "$work/u-boot" --trees bcm2711-rpi- \
    --machines raspberry-pi --destdir "$DESTDIR"
