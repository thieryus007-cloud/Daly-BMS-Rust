#!/bin/sh
# Prépare vendor/matter-ble avant « cargo build » : matter-ble 0.3.4 téléchargé sur crates.io
# (empreinte SHA-256 vérifiée, celle de l'index crates.io) + patches/matter-ble-0.3.4-adapter.patch
# (choix de l'adaptateur Bluetooth par son nom, p. ex. hci1 : sans lui, matter-ble prend le premier
# adaptateur listé par BlueZ, dans un ordre non garanti quand il y en a plusieurs).
# Cargo.toml redirige matter-ble vers vendor/matter-ble ([patch.crates-io]). Sans effet si le
# dossier est déjà prêt pour cette version et ce correctif.
set -eu
cd "$(dirname "$0")"

VERSION=0.3.4
SHA256=04a8a40b3c335acf420bd796b7215cbf1facc68b3b9b5c982b61c04e04ce8b41
PATCH=patches/matter-ble-$VERSION-adapter.patch
DEST=vendor/matter-ble
STAMP="$DEST/.prepared"
WANT="$VERSION $(sha256sum "$PATCH" | cut -d' ' -f1)"

if [ -f "$STAMP" ] && [ "$(cat "$STAMP")" = "$WANT" ]; then
    exit 0
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
curl -fsSL -o "$tmp/matter-ble.crate" "https://static.crates.io/crates/matter-ble/matter-ble-$VERSION.crate"
echo "$SHA256  $tmp/matter-ble.crate" | sha256sum -c --quiet -
tar -xzf "$tmp/matter-ble.crate" -C "$tmp"
# Fins de ligne LF quel que soit le poste qui a extrait le dépôt.
sed 's/\r$//' "$PATCH" > "$tmp/adapter.patch"
patch -s -p1 -d "$tmp/matter-ble-$VERSION" < "$tmp/adapter.patch"
rm -rf "$DEST"
mkdir -p vendor
mv "$tmp/matter-ble-$VERSION" "$DEST"
echo "$WANT" > "$STAMP"
echo "vendor/matter-ble prêt (matter-ble $VERSION + choix de l'adaptateur)"
