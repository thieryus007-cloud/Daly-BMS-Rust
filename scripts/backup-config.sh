#!/usr/bin/env bash
# Sauvegarde des réglages du Pi5 : /etc, programmes et pages installés, bases SQLite (automatismes, alertes,
# événements, musique, Grafana…), états des services, appairages (HomeKit, Matter, Tailscale), réglages de
# démarrage, liste des paquets. De quoi remettre la maison en route sur une autre carte (docs/reprise-secours.md).
#
#   sudo backup-config.sh
#   sudo BACKUP_DIR=... KEEP=5 backup-config.sh
#
# Variables d'environnement :
#   BACKUP_DIR  dossier des archives            (déf. /mnt/nvme/daly-bms/backups/config)
#   KEEP        nombre d'archives à garder      (déf. 7)
#
# config-<date>.tar.zst CONTIENT DES MOTS DE PASSE ET DES CLÉS : lisible par root seulement, jamais sur un partage
# ni dans un dépôt. Les bases sont copiées par l'API de SQLite, donc cohérentes, puis relues.
#
# RESTAURER un fichier ou une base (service arrêté) :
#   sudo tar -tf config-<date>.tar.zst
#   sudo tar -xf config-<date>.tar.zst -C /tmp bases/var/lib/home-rules/home-rules.db
set -euo pipefail
exec 2>&1
D="${BACKUP_DIR:-/mnt/nvme/daly-bms/backups/config}"
KEEP="${KEEP:-7}"
# Passerelle HomeKit des capteurs : son appairage et son code vivent dans son dossier.
HOMEKIT=/home/pi5compute/Daly-BMS-Rust/bridge/mqtt-homekit-sensors
die() { echo "[backup-config] ERREUR : $*"; exit 1; }

[ "$(id -u)" -eq 0 ] || die "lancer avec sudo"
[[ "$D" != /mnt/nvme/* ]] || mountpoint -q /mnt/nvme || die "/mnt/nvme n'est pas monté"
[[ "$KEEP" =~ ^[1-9][0-9]*$ ]] || die "KEEP doit être un nombre"
mkdir -p "$D"
# Dates et tailles se lisent à l'écran ; le contenu, non.
umask 077
exec 9< "$D"
flock -n 9 || die "une sauvegarde est déjà en cours"
[ "$(df -PBM "$D" | awk 'NR==2 {print $4+0}')" -gt 1000 ] || die "moins de 1 Go libre"
rm -rf "$D"/.en-cours.*
V=$(mktemp -d "$D/.en-cours.XXXXXX")
trap 'rm -rf "$V"' EXIT
mkdir "$V/bases" "$V/infos"

python3 - "$V/bases" <<'PY'
import os, shutil, sqlite3, sys
dest = sys.argv[1]
bases = ["/mnt/nvme/daly-bms/matter-history.db"]
for racine, _, noms in os.walk("/var/lib"):
    if racine.startswith(("/var/lib/apt", "/var/lib/dpkg", "/var/lib/santuario-musique/sauvegardes", "/var/lib/wtmpdb")):
        continue
    bases += [os.path.join(racine, n) for n in noms if n.endswith((".db", ".sqlite"))]
for f in sorted(bases):
    cible = dest + f
    os.makedirs(os.path.dirname(cible), exist_ok=True)
    with open(f, "rb") as h:
        if h.read(15) != b"SQLite format 3":
            shutil.copy2(f, cible)  # mosquitto.db : autre format
            continue
    s, c = sqlite3.connect(f"file:{f}?mode=ro", uri=True), sqlite3.connect(cible)
    s.backup(c)
    etat = c.execute("pragma integrity_check").fetchone()[0]
    c.close(); s.close()
    if etat != "ok":
        sys.exit(f"ERREUR : {f} : {etat}")
PY

dpkg-query -W -f '${Package} ${Version}\n' > "$V/infos/paquets.txt"
systemctl list-unit-files --state=enabled --no-pager > "$V/infos/services.txt"
{ lsblk -f; df -h; cat /proc/cmdline; } > "$V/infos/disques.txt"
# Carte d'origine : la reprise refuse d'écraser par erreur celle qui a fait la sauvegarde.
tr -d '\0' < /proc/device-tree/serial-number > "$V/infos/carte.txt" 2> /dev/null || true
crontab -l -u pi5compute > "$V/infos/cron.txt" 2> /dev/null || true

# tar sort en 1 si un fichier change pendant la lecture : accepté (les bases sont copiées à part).
rc=0
tar --zstd -cf "$V/config.tar.zst" --warning=no-file-changed --warning=no-file-ignored \
  --anchored --exclude='*.bak*' --exclude='/var/lib/*.db*' --exclude='/var/lib/*.sqlite*' --exclude='/usr/local/bin/victoria-metrics*' \
  --exclude=/var/lib/grafana/plugins --exclude=/var/lib/grafana/plugins-bundled \
  --exclude="$HOMEKIT/.venv" --exclude="$HOMEKIT/*/__pycache__" \
  -P -C "$V" bases infos /etc /opt/ble-gateway /usr/local/bin /usr/local/share /srv/ota \
  $(ls -d /var/lib/{daly-bms,grafana,home-rules,matter-gateway,bluetooth,tailscale,santuario-*} \
    "$HOMEKIT" /home/pi5compute/.ssh/authorized_keys /boot/firmware/{config,cmdline}.txt 2> /dev/null) || rc=$?
[ $rc -le 1 ] || die "tar $rc"
# Une archive sans les bases ne vaut rien : comparer les listes.
prevues=$(cd "$V" && find bases -type f | sort)
[ "$prevues" = "$(tar -tf "$V/config.tar.zst" -P | grep '^bases/.*[^/]$' | sort)" ] || die "des bases manquent dans l'archive"
sync "$V/config.tar.zst"
nom=config-$(date +%Y%m%d-%H%M).tar.zst
mv "$V/config.tar.zst" "$D/$nom"
echo "[backup-config] $nom ($(du -h "$D/$nom" | cut -f1)), $(wc -l <<< "$prevues") bases relues"

ls -1t "$D"/config-*.tar.zst | tail -n +$((KEEP + 1)) | while read -r vieux; do
    echo "[backup-config] retirée : $(basename "$vieux")"
    rm -f "$vieux"
done
