#!/bin/sh
# Builds rmtfs (BSD-3-Clause), which gives the processor of a Snapdragon's Wi-Fi its
# files (ADR 0068), with the library it speaks through, qrtr (BSD-3-Clause), and
# installs it into the image. Called by third-party.sh.
#
# The sources come from GitHub at build time, checked by their commit hashes.
set -eu

# v1.3
rmtfs=b30a3eb38f9af283f18dbd3c7755653efc52c094
# v1.2
qrtr=b51ffaf22707b6000ecfb894c5b750f3bb7843b2

work="$BUILDDIR/rmtfs"
rm -rf "$work"
mkdir -p "$work"

fetch() {
    git init --quiet "$work/$1"
    git -C "$work/$1" fetch --quiet --depth 1 "https://github.com/linux-msm/$1.git" "$2"
    git -C "$work/$1" checkout --quiet FETCH_HEAD
    test "$(git -C "$work/$1" rev-parse HEAD)" = "$2"
}
fetch rmtfs "$rmtfs"
fetch qrtr "$qrtr"

cc -O2 -I "$work/qrtr/include" -o "$work/program" \
    "$work"/rmtfs/*.c "$work"/qrtr/lib/*.c -ludev -lpthread

usr="$DESTDIR/usr"
install -D --mode=0755 "$work/program" "$usr/bin/rmtfs"
for name in rmtfs qrtr; do
    install -D --mode=0644 "$work/$name/LICENSE" "$usr/share/licenses/$name/LICENSE"
done
