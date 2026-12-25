#!/bin/bash
# The program of a store: it answers with what is wrong around it.
request=$(cat)
case $request in
    count)
        while :; do
            echo again
            sleep 0.05
        done
        ;;
    flood) exec yes '{}' ;;
    endless) exec cat /dev/zero ;;
    update)
        cd /run/hearth/request/game || exit
        echo $(cat kept changed; ls gone 2> /dev/null)
        echo new > changed
        rm -f gone
        exit
        ;;
esac

read -r _ installed _ <<< "$request"
echo "this is for the journal" >&2
echo "read ${#request}"
[ "$PWD" = /run/hearth/program ] || echo "it starts in $PWD"
[ "$HOME" = /run/hearth/home ] || echo "its home is $HOME"
[ "$HEARTH_STORE_STATE" = /run/hearth/state ] || echo "its state is in $HEARTH_STORE_STATE"
touch "$XDG_CACHE_HOME/file" || echo "it has no cache"
touch ./file ~/file 2> /dev/null && echo "it can write in its own files"
[ -z "$(ls -A "$installed" 2>&1)" ] || echo "it sees where it is installed"
umount /run/hearth/program 2> /dev/null && echo "it can unmount its files"
ls /proc/1/fd /proc/1/root/ > /dev/null 2>&1 && echo "it can look into its engine"
[ -S "$XDG_RUNTIME_DIR/bus" ] && echo "it sees the session bus"
[ -S "$XDG_RUNTIME_DIR/hearth-app-network" ] && echo "it can ask for a network itself"
[ -e "$WAYLAND_DISPLAY" ] && echo "it has a display"

kept=$(cat "$HEARTH_STORE_STATE/kept" 2> /dev/null)
echo "kept ${kept:-0}"
echo $((${kept:-0} + 1)) > "$HEARTH_STORE_STATE/kept"
echo game > /run/hearth/request/brought
# Hearth does not wait for what is left, although it holds the output.
sleep 60 &
