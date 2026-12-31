#!/usr/bin/env bash
# Pi5 : prépare ce que le PC vient chercher chaque jour (voir README.md du même dossier).
#
#   sudo preparer-copie-pc.sh [dernier historique déjà sur le PC]   prépare, puis liste les empreintes
#   sudo preparer-copie-pc.sh --nettoyer                            efface la préparation
#
# config-<date>.tar.zst      : les réglages du moment (backup-config.sh).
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
mkdir -p "$D"
BACKUP_DIR=$D KEEP=1 /usr/local/bin/backup-config.sh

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
