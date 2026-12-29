#!/usr/bin/env bash
# Pi5 : prépare ce que le PC vient chercher chaque jour (voir README.md du même dossier).
#
#   sudo preparer-copie-pc.sh [dernier historique déjà sur le PC]   prépare, puis liste les empreintes
#   sudo preparer-copie-pc.sh --nettoyer                            efface la préparation
#
# config-<date>.tar.zst      : /etc, programmes installés, bases SQLite (copiées par l'API de SQLite, donc
#                              cohérentes), états des services, liste des paquets.
# historique-<date>.tar.zst  : la dernière copie de l'historique, déjà relue par backup-redb.sh.
# Contient des mots de passe et des clés : dossier lisible par le seul compte qui vient le chercher.
set -euo pipefail
exec 2>&1
D=/mnt/nvme/daly-bms/copie-pc
CLIENT=${SUDO_USER:-root}
SAUVEGARDES=/mnt/nvme/daly-bms/backups

rm -rf "$D"
[ "${1:-}" = --nettoyer ] && exit 0
mountpoint -q /mnt/nvme || { echo "ERREUR : /mnt/nvme n'est pas monté"; exit 1; }
renice -n 15 $$ > /dev/null
umask 077
mkdir -p "$D/v/bases" "$D/v/infos"

# Bases SQLite : copie cohérente, puis relecture.
python3 - "$D/v/bases" <<'PY'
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

dpkg-query -W -f '${Package} ${Version}\n' > "$D/v/infos/paquets.txt"
systemctl list-unit-files --state=enabled --no-pager > "$D/v/infos/services.txt"
{ lsblk -f; df -h; cat /proc/cmdline; } > "$D/v/infos/disques.txt"
crontab -l -u "$CLIENT" > "$D/v/infos/cron.txt" 2> /dev/null || true

# tar sort en 1 si un fichier change pendant la lecture : accepté (les bases sont copiées à part).
quand=$(date +%Y%m%d-%H%M)
rc=0
tar --zstd -cf "$D/config-$quand.tar.zst" --warning=no-file-changed --warning=no-file-ignored \
  --anchored --exclude='*.bak*' --exclude='/var/lib/*.db*' --exclude='/var/lib/*.sqlite*' --exclude='/usr/local/bin/victoria-metrics*' \
  --exclude=/var/lib/grafana/plugins --exclude=/var/lib/grafana/plugins-bundled \
  -P -C "$D/v" bases infos /etc /opt/ble-gateway /usr/local/bin /usr/local/share /srv/ota \
  $(ls -d /var/lib/{daly-bms,grafana,home-rules,matter-gateway,bluetooth,santuario-*} 2> /dev/null) || rc=$?
[ $rc -le 1 ] || { echo "ERREUR : tar $rc"; exit 1; }
# Une archive sans les bases ne vaut rien : comparer les listes.
prevues=$(cd "$D/v" && find bases -type f | sort)
[ "$prevues" = "$(tar -tf "$D/config-$quand.tar.zst" -P | grep '^bases/.*[^/]$' | sort)" ] || { echo 'ERREUR : des bases manquent dans l’archive'; exit 1; }
rm -rf "$D/v"

dernier=$(ls -1t "$SAUVEGARDES"/metrics.redb.* 2> /dev/null | grep -v '\.partial$' | head -1 || true)
if [ -z "$dernier" ]; then
  echo "ERREUR : aucune sauvegarde de l'historique dans $SAUVEGARDES"; exit 1
fi
nom=historique-${dernier##*.redb.}.tar.zst
if [ "$nom" != "${1:-}" ]; then
  ZSTD_CLEVEL=3 ZSTD_NBTHREADS=2 tar --zstd -cf "$D/$nom" -C "$SAUVEGARDES" "$(basename "$dernier")"
fi
chown -R "$CLIENT" "$D"
cd "$D" && sha256sum -- *.tar.zst
