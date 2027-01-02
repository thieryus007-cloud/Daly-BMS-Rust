#!/usr/bin/env bash
# bms-clock-sync.sh — mise à l'heure nocturne des horloges des BMS Daly.
#
# Les horloges des BMS avancent de 1 à 3 min par heure (mesure du 04/12/2026,
# docs/TRANSITION-architecture-rs485-wnt.md §0). Décision de l'utilisateur du
# 04/12/2026 : le Pi5 les remet à son heure locale chaque nuit
# (contrib/bms-clock-sync.timer, installé par scripts/deploy-pi5.sh).
#
# Passe par l'API de daly-bms-server, POST /api/v1/bms/N/can/clock : même chemin que
# le bouton « Heure Pi5 » de la page « Paramétrages BMS » (attente de la carte,
# écriture FC16 du registre 0x123 par la chaîne RS485 des cartes, accusé, relecture à
# ±5 s). daly-bms journalise aussi chaque écriture :
#   journalctl -u daly-bms | grep ÉCRITURE
#
# Lancement manuel : sudo systemctl start bms-clock-sync.service
# Journal          : journalctl -t bms-clock-sync
# Sortie 0 si tous les packs sont confirmés, 1 sinon (le service apparaît en échec).
set -u

API="${API:-http://127.0.0.1:8080}"
PACKS="${PACKS:-1 2 3}"
# Mot de passe d'écriture choisi sur la page « Paramétrages BMS » ; sans lui, celui d'usine (api/ecriture.rs).
WRITE_PASSWORD="$(cat "${FICHIER_MOT_DE_PASSE:-/var/lib/daly-bms/mot-de-passe-ecriture}" 2> /dev/null || true)"
WRITE_PASSWORD="${WRITE_PASSWORD:-12345678}"
# Attente du serveur (démarrage du Pi5, timer rattrapé au boot).
READY_TIMEOUT_S="${READY_TIMEOUT_S:-600}"

waited=0
until curl -sf -m 10 "$API/api/v1/bms/can/catalog" | grep -q '"write_enabled":true'; do
    if (( waited >= READY_TIMEOUT_S )); then
        echo "ÉCHEC : écritures BMS indisponibles après ${READY_TIMEOUT_S} s ($API/api/v1/bms/can/catalog)"
        exit 1
    fi
    sleep 10
    waited=$((waited + 10))
done

failed=0
for n in $PACKS; do
    ok=0
    for attempt in 1 2; do
        # Par l'entrée standard : le mot de passe ne paraît pas dans la liste des processus.
        out=$(printf '{"password":"%s","confirm":true}' "$WRITE_PASSWORD" \
            | curl -s -m 200 -w '\n%{http_code}' -X POST -H 'Content-Type: application/json' -d @- \
                "$API/api/v1/bms/$n/can/clock")
        code=${out##*$'\n'}
        body=${out%$'\n'*}
        if [[ "$code" == "200" ]]; then
            echo "pack $n : mis à l'heure — $body"
            ok=1
            break
        fi
        echo "pack $n : essai $attempt non confirmé (HTTP $code) — $body"
        (( attempt == 1 )) && sleep 30
    done
    (( ok )) || failed=1
    sleep 5
done
exit "$failed"
