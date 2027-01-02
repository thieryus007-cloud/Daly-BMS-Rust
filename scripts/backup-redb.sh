#!/usr/bin/env bash
# =============================================================================
# backup-redb.sh — sauvegarde périodique de la base metrics-store (redb)
# =============================================================================
#
# POURQUOI (#3, incident 2026-07-09) : `TimeoutStartSec=infinity` +
# l'ouverture redb en tâche de fond garantissent que le service REMONTE après
# une coupure, mais ne protègent PAS contre une corruption AVÉRÉE (bitflip,
# panne NVMe) : dans ce cas la quarantaine automatique
# (`open_metrics_store_with_quarantine`) met la base de côté et en recrée une
# VIDE → l'historique est perdu. Ce script en garde des copies pour pouvoir
# restaurer.
#
# COHÉRENCE : service en marche, c'est lui qui copie (`POST /api/v1/redb/sauvegarde`) :
# il suspend ses écritures pendant la copie, les mesures attendent en mémoire. Un `cp`
# de la base en cours d'écriture donne un fichier qui ne se rouvre pas : le script ne le
# fait que si le service est arrêté. Chaque copie est ensuite rouverte et relue en entier
# par `verifier-base` ; abîmée, elle est effacée et les précédentes restent.
#
# USAGE :
#   backup-redb.sh                 # valeurs par défaut
#   DB_PATH=... BACKUP_DIR=... KEEP=5 backup-redb.sh
#
# Variables d'environnement (surchargables) :
#   DB_PATH     chemin de la base redb      (déf. /mnt/nvme/daly-bms/metrics.redb)
#   BACKUP_DIR  dossier des sauvegardes     (déf. /mnt/nvme/daly-bms/backups)
#   KEEP        nombre de copies à garder   (déf. 3)
#   API         daly-bms-server             (déf. http://127.0.0.1:8080)
#
# ⚠ Par défaut la sauvegarde est sur le MÊME NVMe que la base : cela protège
# de la corruption logique / quarantaine / suppression accidentelle, PAS d'une
# panne matérielle du disque. Pour une vraie protection, viser un autre support
# (BACKUP_DIR sur un second disque, ou rsync vers une autre machine — voir la
# doc en fin de fichier).
# -----------------------------------------------------------------------------
set -euo pipefail

DB_PATH="${DB_PATH:-/mnt/nvme/daly-bms/metrics.redb}"
BACKUP_DIR="${BACKUP_DIR:-/mnt/nvme/daly-bms/backups}"
KEEP="${KEEP:-3}"
API="${API:-http://127.0.0.1:8080}"
VERIFIER="${VERIFIER:-/usr/local/bin/verifier-base}"

log() { echo "[backup-redb] $*"; }
die() { echo "[backup-redb] ERREUR : $*" >&2; exit 1; }

[ -f "$DB_PATH" ] || die "base introuvable : $DB_PATH"

base_name="$(basename "$DB_PATH")"
mkdir -p "$BACKUP_DIR"

# ── Verrou anti-concurrence (best-effort) ────────────────────────────────────
# Empêche qu'un lancement manuel ET le timer (ou le rattrapage Persistent au
# 1er `enable`) copient la base en même temps. flock (consultatif) directement
# sur le RÉPERTOIRE de sauvegarde, via un fd en lecture seule : aucun fichier de
# verrou à créer ni à permissionner (le répertoire est ouvrable en lecture que
# le script tourne en root — lancement manuel — ou en dalybms — service). Si
# flock est indisponible, on continue sans (dégradé) plutôt que d'échouer.
# Les accolades comptent : `exec 9<… 2>/dev/null` couperait la sortie d'erreur de tout
# le script, et un échec ne dirait plus pourquoi.
if { exec 9<"$BACKUP_DIR"; } 2>/dev/null && command -v flock >/dev/null 2>&1; then
    if ! flock -n 9; then
        log "une sauvegarde est déjà en cours (verrou tenu) — abandon"
        exit 0
    fi
fi

# ── Nettoyage des .partial orphelins ─────────────────────────────────────────
# Un run interrompu (reboot/kill pendant la copie) laisse un `.partial` que la
# rotation ignore volontairement → il s'accumulerait. Le verrou étant tenu,
# aucun autre run n'écrit un `.partial` en ce moment : on peut les purger.
for orphan in "$BACKUP_DIR/${base_name}."*.partial; do
    [ -e "$orphan" ] || continue
    log "purge d'un .partial orphelin (run précédent interrompu) : $orphan"
    rm -f "$orphan"
done

# ── Garde-fou espace disque : refuser si l'espace libre < 1.2× la taille base ─
db_bytes=$(stat -c '%s' "$DB_PATH")
avail_bytes=$(df -PB1 "$BACKUP_DIR" | awk 'NR==2 {print $4}')
need_bytes=$(( db_bytes + db_bytes / 5 ))   # taille + 20 % de marge
if [ "$avail_bytes" -lt "$need_bytes" ]; then
    die "espace insuffisant dans $BACKUP_DIR (libre=$(( avail_bytes/1048576 )) Mo, requis≈$(( need_bytes/1048576 )) Mo). Baisser KEEP ou changer BACKUP_DIR."
fi

# ── Copie horodatée ───────────────────────────────────────
ts="$(date +%Y%m%d_%H%M%S)"
dest="$BACKUP_DIR/${base_name}.${ts}"
tmp="${dest}.partial"

log "copie $DB_PATH ($(( db_bytes/1048576 )) Mo) → $dest"
t0=$(date +%s)
# Le fichier n'est renommé qu'une fois complet et relu (une copie interrompue ou abîmée
# ne passe jamais pour une sauvegarde valide).
if systemctl is-active -q daly-bms; then
    reponse=$(curl -sS --fail-with-body -m 900 -X POST "$API/api/v1/redb/sauvegarde") || die "daly-bms n'a pas fait la copie : ${reponse:-pas de réponse}"
    log "copie faite par daly-bms : $reponse"
    mv "$BACKUP_DIR/${base_name}.copie.partial" "$tmp"
else
    cp --reflink=auto "$DB_PATH" "$tmp"
    sync "$tmp"
fi
log "copie terminée en $(( $(date +%s) - t0 )) s"
if [ ! -x "$VERIFIER" ]; then
    log "ATTENTION : copie non relue, $VERIFIER est absent (cargo build --release -p metrics-store --bin verifier-base)"
elif releve=$("$VERIFIER" "$tmp" 2>&1); then
    log "copie relue en entier : $(echo "$releve" | tail -1)"
else
    rm -f "$tmp"
    die "copie abîmée, effacée : $(echo "$releve" | tail -1)"
fi
mv "$tmp" "$dest"

# ── Rotation : ne garder que les KEEP plus récentes ──────────────────────────
mapfile -t backups < <(ls -1t "$BACKUP_DIR/${base_name}."* 2>/dev/null | grep -v '\.partial$' || true)
if [ "${#backups[@]}" -gt "$KEEP" ]; then
    for old in "${backups[@]:$KEEP}"; do
        log "purge ancienne sauvegarde : $old"
        rm -f "$old"
    done
fi

log "OK — $(ls -1 "$BACKUP_DIR/${base_name}."* 2>/dev/null | grep -vc '\.partial$') sauvegarde(s) conservée(s) dans $BACKUP_DIR"

# =============================================================================
# RESTAURATION (manuelle, service arrêté) :
#   sudo systemctl stop daly-bms
#   sudo mv /mnt/nvme/daly-bms/metrics.redb /mnt/nvme/daly-bms/metrics.redb.avant-restore
#   sudo cp /mnt/nvme/daly-bms/backups/metrics.redb.<TS> /mnt/nvme/daly-bms/metrics.redb
#   sudo chown dalybms:dalybms /mnt/nvme/daly-bms/metrics.redb
#   sudo systemctl start daly-bms
#
# SAUVEGARDE HORS-MACHINE (recommandé en complément) — exemple vers une autre
# machine, à mettre dans un cron/timer séparé :
#   rsync -a --delete /mnt/nvme/daly-bms/backups/ user@autre-hote:/backups/daly-bms/
# =============================================================================
