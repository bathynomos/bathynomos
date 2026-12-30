#!/bin/sh
# Signs the files of a release with the keys in the environment, which are only ever written
# to memory: sign.sh <version> <directory of the files> <directory for the signed ones>
set -eu
umask 077

: "${BOOT_KEY:?is not set}" "${BOOT_CERTIFICATE:?is not set}"
: "${UPDATE_KEY:?is not set}" "${PASSPHRASE:?is not set}"

keys=$(mktemp --directory --tmpdir=/dev/shm)
trap 'gpgconf --homedir "$keys/update" --kill all; rm --recursive "$keys"' EXIT

printf '%s\n' "$BOOT_CERTIFICATE" > "$keys/boot-certificate.pem"
printf '%s\n' "$BOOT_KEY" | openssl pkey -passin env:PASSPHRASE -out "$keys/boot-key.pem"

mkdir "$keys/update"
printf '%s\n' "$PASSPHRASE" > "$keys/passphrase"
printf '%s\n' "pinentry-mode loopback" "passphrase-file $keys/passphrase" > "$keys/update/gpg.conf"
printf '%s\n' "$UPDATE_KEY" | gpg --homedir "$keys/update" --batch --quiet --import

unset BOOT_KEY BOOT_CERTIFICATE UPDATE_KEY PASSPHRASE
target/debug/bathynomos-release "$1" "$2" "$3" \
  --boot-key "$keys/boot-key.pem" \
  --boot-certificate "$keys/boot-certificate.pem" \
  --update-key "$keys/update"
