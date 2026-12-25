#!/bin/sh
# Stands in for hearth-computer in the tests: a computer that is the directory $WORLD.
#   asked         every question so far, a line each
#   fail-<q>      the question <q> ends with the status in it; once if `once-<q>` is there
#   say-<q>       what the question <q> answers, in place of the below
#   asleep        it answers nothing but `wake`, which removes it if `can-wake` is there
#   address       where it answers
#   open          the number of the game open, or null
#   games         what it offers, in JSON
#   covers/<n>    the cover of the game <n>
#   opens-next    the number of a game that opens once another is closed
#   typed         the digits were typed
set -eu
echo "$*" >>"$WORLD/asked"
question=$1
shift
while [ $# -gt 0 ]; do
    case $1 in
    --directory) directory=$2 ;;
    --game) game=$2 ;;
    --output) output=$2 ;;
    --address) paired_at=$2 ;;
    esac
    shift 2
done

fail_if_told() {
    if [ -e "$WORLD/fail-$question" ]; then
        status=$(cat "$WORLD/fail-$question")
        if [ -e "$WORLD/once-$question" ]; then
            rm "$WORLD/fail-$question" "$WORLD/once-$question"
        fi
        exit "$status"
    fi
}

[ "$question" = pair ] || fail_if_told
if [ -e "$WORLD/say-$question" ]; then
    cat "$WORLD/say-$question"
    exit
fi

status() {
    if [ -e "$WORLD/asleep" ]; then
        exit 3
    fi
    printf '{"name":"Desktop","address":"%s","open":%s}\n' \
        "$(cat "$WORLD/address")" "$(cat "$WORLD/open")"
}

case $question in
pair)
    printf '{"digits":"%04d"}\n' "$(grep -c '^pair' "$WORLD/asked")"
    fail_if_told
    while [ ! -e "$WORLD/typed" ]; do sleep 0.01; done
    printf 'name = "Desktop"\naddress = "%s"\nhardware_address = [2, 0, 0, 0, 0, 1]\n' \
        "$paired_at" >"$directory/computer.toml"
    echo certificate >"$directory/computer.pem"
    echo '{"name":"Desktop"}'
    ;;
status) status ;;
wake)
    if [ -e "$WORLD/can-wake" ]; then rm -f "$WORLD/asleep"; fi
    status
    ;;
games) cat "$WORLD/games" ;;
cover) cp "$WORLD/covers/$game" "$output" ;;
close)
    if [ "$(cat "$WORLD/open")" = "$game" ]; then
        if [ -e "$WORLD/opens-next" ]; then
            mv "$WORLD/opens-next" "$WORLD/open"
        else
            echo null >"$WORLD/open"
        fi
    fi
    ;;
esac
