#!/usr/bin/env bash
# Lance une sauvegarde du Pi5 et note son résultat pour l'écran Système (docs/dashboards/ecrans/11-systeme.md).
#
#   santuario-sauvegarde.sh reglages | historique | systeme
#
# Appelé par les unités systemd, qui donnent :
#   CREDENTIALS_DIRECTORY/garder   nombre de copies à garder, choisi à l'écran ; relu ici, borné, jamais exécuté
#   STATE_DIRECTORY                etat.json : {"debut", "fin", "ok", "message"}, heures Unix en secondes
#   RUNTIME_DIRECTORY              présent seulement pendant la sauvegarde
set -uo pipefail
case "${1:-}" in
    reglages)   commande=backup-config.sh;     garder=7; max=30 ;;
    historique) commande=backup-redb.sh;       garder=3; max=7 ;;
    systeme)    commande=backup-sdcard-pi5.sh; garder=2; max=4 ;;
    *) echo "sauvegarde inconnue : ${1:-}" >&2; exit 2 ;;
esac
ici="${COMMANDES:-/usr/local/bin}"
etat="${STATE_DIRECTORY:?}/etat.json"
sortie="${RUNTIME_DIRECTORY:?}/sortie"

voulu="$(head -c 8 "${CREDENTIALS_DIRECTORY:-/nulle-part}/garder" 2> /dev/null || true)"
if [[ "$voulu" =~ ^[1-9][0-9]?$ ]] && [ "$voulu" -le "$max" ]; then garder=$voulu; fi

noter() { # fin ok message
    printf '{"debut":%s,"fin":%s,"ok":%s,"message":"%s"}\n' "$debut" "$1" "$2" "$3" > "$etat.neuf" && mv "$etat.neuf" "$etat"
}
debut=$(date +%s)
noter null null ""
KEEP=$garder "$ici/$commande" 2>&1 | tee "$sortie"
rc=${PIPESTATUS[0]}
if [ "$rc" -eq 0 ]; then
    noter "$(date +%s)" true ""
else
    message="$(tr '\r' '\n' < "$sortie" | sed -n 's/.*ERREUR *: *//p' | tail -1 | tr -d '\000-\037"\\' | cut -c1-200)"
    noter "$(date +%s)" false "${message:-code $rc}"
fi
exit "$rc"
