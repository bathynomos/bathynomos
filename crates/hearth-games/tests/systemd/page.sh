#!/bin/sh
# Stands for hearth-web where WPE WebKit is not installed: it finds what the
# unit of a page has, and says that the page cannot be reached.
set -eu
cat | grep -q '"page":"https://hearth.invalid/"'
test -S "$WAYLAND_DISPLAY"
touch "$HOME/written"
echo '{"failed":"unreachable"}'
