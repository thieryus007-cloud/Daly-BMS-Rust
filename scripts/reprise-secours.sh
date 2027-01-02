#!/usr/bin/env bash
# Remet la maison en route sur la carte de secours, à partir des sauvegardes (docs/reprise-secours.md).
#
#   sudo reprise-secours.sh <hat|ipcbox> <dossier> [--meme-carte]
#
#   hat | ipcbox   boîtier où se trouve la carte de secours : ancienne base avec son HAT RS485, ou IPCBOX-CM5-A
#   <dossier>      contient config-<date>.tar.zst et, si possible, historique-<date>.tar.zst ; les derniers sont pris
#   --meme-carte   remet les sauvegardes sur la carte même d'où elles viennent ; refusé sans cette option
#
# La carte démarre déjà sur l'image du système. Le script arrête les services, remet réglages, programmes, bases et
# historique, puis règle les ports du boîtier. Rien n'est redémarré : le faire ensuite.
# RACINE=<dossier> agit sur une copie du système, sans toucher aux services (essais).
set -euo pipefail
RACINE=${RACINE:-}; base=${1:-}; dossier=${2:-}; option=${3:-}
die() { echo "ERREUR : $*" >&2; exit 1; }
etape() { echo "== $(date +%T)  $*"; }
[[ "$base" =~ ^(hat|ipcbox)$ ]] && [ -d "$dossier" ] || { sed -n '4,8s/^# \{0,1\}//p' "$0"; exit 2; }
[ "$(id -u)" -eq 0 ] || die "lancer avec sudo"
dernier() { find "$dossier" -maxdepth 1 -name "$1-*.tar.zst" | sort | tail -1; }
reglages=$(dernier config); historique=$(dernier historique)
[ -n "$reglages" ] || die "aucune archive config-*.tar.zst dans $dossier"

travail=$(mktemp -d "$RACINE/var/tmp/reprise.XXXXXX"); trap 'rm -rf "$travail"' EXIT
etape "lecture de $(basename "$reglages")"
tar --zstd -tf "$reglages" -P > "$travail/liste" || die "archive illisible : prendre la précédente"
grep -q '^bases/' "$travail/liste" || die "archive sans bases"
tar --zstd -xf "$reglages" -C "$travail" bases infos
if [ "$option" != --meme-carte ] && [ -f "$travail/infos/carte.txt" ] && [ -z "$RACINE" ]; then
    [ "$(cat "$travail/infos/carte.txt")" != "$(tr -d '\0' < /proc/device-tree/serial-number)" ] ||
        die "ces sauvegardes viennent de cette carte même ; ajouter --meme-carte si c'est voulu"
fi

services=$(grep -oE '^/etc/systemd/system/[a-z0-9-]+\.service$' "$travail/liste" | xargs -n1 basename | sort)
if [ -z "$RACINE" ]; then
    etape "arrêt des services"
    # daly-bms d'abord et sans limite de temps : il referme sa base.
    for u in santuario-pare-feu.timer santuario-pare-feu.path $services grafana-server.service; do systemctl stop "$u" 2> /dev/null || true; done
fi

etape "réglages, programmes et états"
# fstab et démarrage restent ceux de la carte de secours : ils désignent ses propres partitions.
tar --zstd -xpf "$reglages" -P --numeric-owner --transform "s|^/|$RACINE/|" \
    --exclude=/etc/fstab --exclude=/etc/machine-id --exclude='/boot/*' --exclude='bases*' --exclude='infos*'
etape "bases"
(cd "$travail/bases" && find . -type f -printf '%P\n') | while read -r f; do
    cible="$RACINE/$f"; mkdir -p "$(dirname "$cible")"
    rm -f "$cible-wal" "$cible-shm"
    # Propriétaire et droits : ceux du fichier en place, sinon ceux de son dossier.
    modele=$cible; [ -e "$modele" ] || modele=$(dirname "$cible")
    qui=$(stat -c %u:%g "$modele"); droits=640; [ ! -f "$cible" ] || droits=$(stat -c %a "$cible")
    install -m "$droits" "$travail/bases/$f" "$cible"; chown "$qui" "$cible"
done

place=$RACINE/mnt/nvme/daly-bms; mkdir -p "$place"
if [ -n "$historique" ]; then
    libre=$(df -PBG "$RACINE/mnt/nvme" | awk 'NR==2 {print $4+0}')
    if [ "$libre" -ge 8 ]; then
        etape "historique : $(basename "$historique")"
        tar --zstd -xf "$historique" -C "$travail"
        neuf=$(find "$travail" -maxdepth 2 -name 'metrics.redb*' | head -1)
        [ -n "$neuf" ] || die "pas de base dans $(basename "$historique")"
        [ ! -e "$place/metrics.redb" ] || mv "$place/metrics.redb" "$place/metrics.redb.avant-reprise"
        mv "$neuf" "$place/metrics.redb"
    else
        echo "   moins de 8 Go libres : historique laissé de côté, le service repart avec une base neuve"
    fi
fi

chown -R --reference="$RACINE/var/lib/daly-bms" "$place"

etape "ports du boîtier : $base"
RACINE=$RACINE bash "$RACINE/usr/local/bin/boitier-cm5.sh" "$base" | grep -E '^(==|écrit|absent)' || die "réglage du boîtier"
[ -n "$RACINE" ] || { systemctl daemon-reload; sync; }
etape "prêt"
echo "Redémarrer (sudo reboot), puis contrôler : boitier-cm5.sh verifier"
