#!/bin/sh
# =============================================================================
# dvcc-activation-gx.sh — active DVCC piloté par le BMS agrégé (étape S1 de
# docs/PLAN-dvcc-bms-agrege.md). S'exécute SUR le GX (sh BusyBox).
#
# Depuis le Pi5, l'utilisateur présent, hors plein soleil :
#   ssh -i ~/.ssh/id_nanopi root@192.168.1.120 'sh -s' < scripts/dvcc-activation-gx.sh
# Retour arrière : scripts/dvcc-retour-arriere-gx.sh (même usage).
#
# Ordre :
#   1. publish_info = true, service relancé : battery.mqtt_bms (instance 150)
#      publie /Info/*. Arrêt si le service n'apparaît pas.
#   2. MaxChargeCurrent utilisateur = -1 (désactivé) : sans cela, le plafond de
#      90 A, inactif tant que DVCC est coupé, s'appliquerait en plus de la CCL
#      des packs (relevé 22/11–05/12 : charge solaire au-dessus de 90 A presque
#      chaque jour). Le retour arrière le remet à 90.
#   3. BmsInstance = 150 (choix explicite du BMS), puis Bol = 1 (DVCC activé).
# =============================================================================
set -u
S=com.victronenergy.settings
CFG=/data/daly-bms/config.toml

sv() {
    r=$(dbus -y "$1" "$2" SetValue "$3" 2>&1 | tr -d '\n')
    case "$r" in 0|*"= 0") echo "   $2 ← ${3#%}" ;; *) echo "   ÉCHEC $2 ← ${3#%} : $r"; return 1 ;; esac
}

echo "1. publish_info = true, service relancé"
grep -q '^\[venus\.dvcc_bms\]' "$CFG" || { echo "ARRÊT : section [venus.dvcc_bms] absente de $CFG"; exit 1; }
sed -i 's/^publish_info *= *false/publish_info = true/' "$CFG"
grep -n '^publish_info' "$CFG"
svc -t /service/dbus-mqtt-venus
i=0
until dbus -y | grep -q 'battery\.mqtt_bms'; do
    i=$((i + 1))
    [ $i -ge 30 ] && { echo "ARRÊT : battery.mqtt_bms absent après 30 s — DVCC non activé"; exit 1; }
    sleep 1
done
sleep 8
echo "   battery.mqtt_bms présent ; CCL publiée = $(dbus -y com.victronenergy.battery.mqtt_bms /Info/MaxChargeCurrent GetValue | sed 's/^value = //')"

echo "2-3. Plafond utilisateur désactivé, BMS 150, DVCC activé"
sv $S /Settings/SystemSetup/MaxChargeCurrent %-1 || exit 1
sv $S /Settings/SystemSetup/BmsInstance %150 || exit 1
sv $S /Settings/Services/Bol %1 || exit 1
echo "   fait à $(date -u +%T) UTC"
