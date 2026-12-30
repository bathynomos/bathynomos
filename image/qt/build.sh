#!/bin/sh
# Builds Qt Qml (LGPL-3.0-only), the library that runs the interface, from the source of
# the Qt that is installed, with the patches beside this file, and installs it over that
# of Qt. Called by third-party.sh for the image, and by CI for the tests of the shell.
#
# The patches are commits of Qt's branch 6.12, without their tests, for one fault: an object
# made while garbage is being collected can lose for good the properties that QML declares
# in it, such as the focus of a row (QTBUG-152364). They are dropped with the release after
# 6.12.1, which has them:
# - 0001: 28208b07e228, which the other needs.
# - 0002: 05e8f27e726c, the repair.
#
# The source comes from GitHub at build time, checked by its commit hash.
set -eu

source=https://github.com/qt/qtdeclarative.git
# v6.12.1
commit=935c3c01bc74fee3b8725ae502cd67bb99e3b7e2

here=$(dirname "$(realpath "$0")")
qmake=${QMAKE:-qmake6}
version=$("$qmake" -query QT_VERSION)
work="$BUILDDIR/qt"
rm -rf "$work"
git init --quiet "$work/source"
cd "$work/source"
git fetch --quiet --depth 1 "$source" "refs/tags/v$version"
git checkout --quiet FETCH_HEAD
if [ "$(git rev-parse HEAD)" != "$commit" ]; then
    echo "the patches are for Qt 6.12.1, and Qt $version is installed: it may have them" >&2
    exit 1
fi
git apply "$here"/patches/*.patch

# A build has the paths of its own directory in what it makes, unless told otherwise. The
# tools of Qt that it makes and runs then find Qt by the variable.
libraries=$("$qmake" -query QT_INSTALL_LIBS)
export LD_LIBRARY_PATH="$libraries"
cmake -S . -B "$work/build" \
    -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_BUILD_WITH_INSTALL_RPATH=ON \
    -DCMAKE_PREFIX_PATH="$("$qmake" -query QT_INSTALL_PREFIX)"
cmake --build "$work/build" --target Qml --parallel "$(nproc)"

library=libQt6Qml.so.$version
install -D --strip --mode=0755 "$work/build/lib/$library" \
    "$DESTDIR$libraries/$library"
