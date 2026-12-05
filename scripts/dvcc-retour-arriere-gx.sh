#!/bin/sh
# =============================================================================
# dvcc-retour-arriere-gx.sh — remet le GX dans l'état d'avant DVCC
# (docs/PLAN-dvcc-bms-agrege.md §3.4). S'exécute SUR le GX (sh BusyBox).
#
# Depuis le Pi5 :
#   ssh -i ~/.ssh/id_nanopi root@192.168.1.120 'sh -s' < scripts/dvcc-retour-arriere-gx.sh
#
# Ordre voulu : DVCC et BMS coupés d'abord, puis BmsPresent remis à 0 dans la
# foulée (quelques secondes). Un chargeur qui garde BmsPresent = 1 sans BMS
# passe en erreur #67 et arrête de charger.
#
# État restauré (relevé le 04/12/2026) : Bol = 0, BmsInstance = -1,
# MaxChargeCurrent = 90 A, publish_info = false, BmsPresent = 0 et
# NetworkMode = 0 sur les 6 MPPT et l'Inverter RS, Multi /Dc/0/MaxChargeCurrent
# = 40 A (DVCC l'augmente en RAM quand un BMS est actif).
# =============================================================================
set -u
S=com.victronenergy.settings
CFG=/data/daly-bms/config.toml

# dbus-cli : un argument préfixé de % est évalué (%0 → entier 0, %-1 → -1).
sv() {
    r=$(dbus -y "$1" "$2" SetValue "$3" 2>&1 | tr -d '\n')
    case "$r" in 0|*"= 0") echo "   $1 $2 ← ${3#%}" ;; *) echo "   ÉCHEC $1 $2 ← ${3#%} : $r" ;; esac
}
g() { dbus -y "$1" "$2" GetValue 2>/dev/null | sed 's/^value = //' | tr -d '\n'; }

echo "1. DVCC désactivé, BMS automatique, plafond utilisateur 90 A"
sv $S /Settings/Services/Bol %0
sv $S /Settings/SystemSetup/BmsInstance %-1
sv $S /Settings/SystemSetup/MaxChargeCurrent %90

echo "2. Publication de /Info/* arrêtée (publish_info = false) et service relancé"
sed -i 's/^publish_info *= *true/publish_info = false/' "$CFG"
grep -n '^publish_info' "$CFG"
svc -t /service/dbus-mqtt-venus
sleep 12

echo "3. BmsPresent = 0 et NetworkMode = 0 sur les MPPT et l'Inverter RS"
for s in $(dbus -y | grep -E 'solarcharger\.|inverter\.'); do
    sv "$s" /Settings/BmsPresent %0
    [ -n "$(g "$s" /Link/NetworkMode)" ] && sv "$s" /Link/NetworkMode %0
done
VC=$(dbus -y | grep 'vecan\.' | head -n 1)
[ -n "$VC" ] && sv "$VC" /Link/NetworkMode %0

echo "4. Multi : courant de charge remis à 40 A"
V=$(dbus -y | grep 'vebus\.' | head -n 1)
[ -n "$V" ] && sv "$V" /Dc/0/MaxChargeCurrent %40

sleep 5
echo "5. Relevé"
printf "   Bol=%s BmsInstance=%s MaxChargeCurrent=%s ActiveBms=%s\n" \
    "$(g $S /Settings/Services/Bol)" "$(g $S /Settings/SystemSetup/BmsInstance)" \
    "$(g $S /Settings/SystemSetup/MaxChargeCurrent)" "$(g com.victronenergy.system /ActiveBmsService)"
for s in $(dbus -y | grep -E 'solarcharger\.|inverter\.'); do
    printf "   %-55s BmsPresent=%s NetworkMode=%s Erreur=%s\n" "$s" \
        "$(g "$s" /Settings/BmsPresent)" "$(g "$s" /Link/NetworkMode)" "$(g "$s" /ErrorCode)"
done
dbus -y | grep -q 'battery\.mqtt_bms' && echo "   ATTENTION : battery.mqtt_bms encore présent" || echo "   battery.mqtt_bms absent (attendu)"
