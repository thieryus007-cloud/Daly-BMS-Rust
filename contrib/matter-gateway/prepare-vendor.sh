#!/bin/sh
# Prépare vendor/ avant « cargo build » : crates téléchargés sur crates.io (empreinte SHA-256
# vérifiée, celle de l'index crates.io) puis corrigés par patches/ :
# - matter-ble 0.3.4 + matter-ble-0.3.4-adapter.patch : choix de l'adaptateur Bluetooth par son
#   nom, p. ex. hci1 (sans lui, matter-ble prend le premier adaptateur listé par BlueZ, dans un
#   ordre non garanti quand il y en a plusieurs) ;
# - matter-controller 0.19.0 + matter-controller-0.19.0-santuario.patch : file d'abonnement
#   de 1024 rapports au lieu de 256 (un rapport complet de Thingy:53 en compte 436 : à 256 il
#   débordait, et la passerelle relisait tout le nœud) ; Node::subscribe_filtered, abonnement
#   avec filtre d'événements (après un redémarrage de la passerelle, l'appareil ne renvoie pas
#   les événements déjà reçus) ; échéance de réponse réarmée à chaque morceau du rapport
#   d'amorçage, comme chip (un appareil endormi reçoit chaque accusé à son réveil suivant :
#   un amorçage en plusieurs morceaux dépassait les 30 s d'une seule échéance) ;
# - matter-commissioning 0.11.0 + matter-commissioning-0.11.0-progress.patch : chaque étape
#   franchie est signalée (la bibliothèque ne donne que le résultat final), déroulement inchangé.
# Cargo.toml redirige ces crates vers vendor/ ([patch.crates-io]). Sans effet pour un dossier
# déjà prêt pour cette version et ce correctif.
set -eu
cd "$(dirname "$0")"

# prepare <crate> <version> <sha256 du .crate> <correctif>
prepare() {
    name=$1 version=$2 sha256=$3 patchfile=$4
    dest=vendor/$name
    stamp="$dest/.prepared"
    want="$version $(sha256sum "$patchfile" | cut -d' ' -f1)"
    if [ -f "$stamp" ] && [ "$(cat "$stamp")" = "$want" ]; then
        return 0
    fi
    tmp=$(mktemp -d)
    curl -fsSL -o "$tmp/$name.crate" "https://static.crates.io/crates/$name/$name-$version.crate"
    echo "$sha256  $tmp/$name.crate" | sha256sum -c --quiet -
    tar -xzf "$tmp/$name.crate" -C "$tmp"
    # Fins de ligne LF quel que soit le poste qui a extrait le dépôt.
    sed 's/\r$//' "$patchfile" > "$tmp/fix.patch"
    patch -s -p1 -d "$tmp/$name-$version" < "$tmp/fix.patch"
    rm -rf "$dest"
    mkdir -p vendor
    mv "$tmp/$name-$version" "$dest"
    rm -rf "$tmp"
    echo "$want" > "$stamp"
    echo "vendor/$name prêt ($name $version + $(basename "$patchfile"))"
}

prepare matter-ble 0.3.4 \
    04a8a40b3c335acf420bd796b7215cbf1facc68b3b9b5c982b61c04e04ce8b41 \
    patches/matter-ble-0.3.4-adapter.patch
prepare matter-controller 0.19.0 \
    e8adabc387c0b202312c9fa12bf8323368046ee136441e4098a9a1a4144cff0e \
    patches/matter-controller-0.19.0-santuario.patch
prepare matter-commissioning 0.11.0 \
    515d0077a74a46b4ae05d23b6c01103d9f672c02b274384a617c59b147d2cf47 \
    patches/matter-commissioning-0.11.0-progress.patch
