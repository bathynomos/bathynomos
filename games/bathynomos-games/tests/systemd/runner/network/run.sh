#!/bin/sh
# The program of an engine that has a network and knows nothing of BathynomOS: it
# writes what is wrong around it, then plays until it is told to end.
save=$1
service=$XDG_RUNTIME_DIR/bathynomos-app-network
fault() {
    echo "$1" >> "$save/found"
}
: > "$save/found"
[ "$(tr '\0' ' ' < /proc/1/cmdline | cut -d ' ' -f 1)" = /usr/bin/bathynomos-engine-init ] ||
    fault "it has no init"
[ -S "$WAYLAND_DISPLAY" ] || fault "it has no display"
[ -S "$service" ] && fault "it reaches the service that joins networks"
unshare --user --map-root-user --mount sh -c 'umount "$1" 2> /dev/null; [ -S "$1" ]' sh "$service" &&
    fault "it reaches that service in a namespace of its own"
grep -q '^nameserver ' /run/systemd/resolve/stub-resolv.conf || fault "it has no resolver"
tail -n +3 /proc/net/dev | cut -d : -f 1 | tr -d ' ' > "$save/interfaces"
trap 'echo > "$save/told"; exit 3' TERM
mv "$save/found" "$save/faults"
while :; do
    echo >> "$save/played"
    sleep 0.1
done
