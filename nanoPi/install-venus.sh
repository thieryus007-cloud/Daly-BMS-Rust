#!/bin/bash
# =============================================================================
# install-venus.sh — Déploiement de dbus-mqtt-venus sur Venus OS (GX Cerbo GX MK3)
# =============================================================================
#
# Usage (normalement via `make install-venus`, qui compile en Cortex-A53) :
#   RELEASE_DIR=target/venus-a53/aarch64-unknown-linux-gnu/release ./nanoPi/install-venus.sh 192.168.1.120
#
# RELEASE_DIR : dossier contenant le binaire dbus-mqtt-venus à déployer
#   (défaut : target/<cible ARCH>/release). Le binaire du GX ne doit JAMAIS être
#   compilé avec target-cpu=native sur le Pi5 (A76 → SIGILL sur le A53 du GX).
#
# Prérequis (une seule fois) :
#   ssh-copy-id root@192.168.1.120   # pour ne plus jamais saisir de mot de passe
#
# =============================================================================

set -euo pipefail

GX_IP="${1:-192.168.1.120}"
GX_USER="root"
GX_SSH="${GX_USER}@${GX_IP}"
INSTALL_DIR="/data/daly-bms"
SERVICE_DIR="/data/etc/sv"
ACTIVE_DIR="/service"

# SSH ControlMaster : une seule connexion / une seule auth pour tout le script
SSH_SOCKET="/tmp/ssh-nanopi-$$.sock"
SSH_OPTS="-o ControlMaster=auto -o ControlPath=${SSH_SOCKET} -o ControlPersist=60 -o ConnectTimeout=10"
SCP_OPTS="-o ControlMaster=auto -o ControlPath=${SSH_SOCKET} -o ControlPersist=60 -o ConnectTimeout=10"

cleanup() {
    ssh ${SSH_OPTS} -O exit "${GX_SSH}" 2>/dev/null || true
}
trap cleanup EXIT

# Architecture : aarch64 (GX Cerbo GX MK3, défaut) ou armv7 (Venus OS 32-bit)
if [ "${ARCH:-}" = "armv7" ]; then
    TARGET="armv7-unknown-linux-gnueabihf"
else
    TARGET="aarch64-unknown-linux-gnu"
fi
RELEASE_DIR="${RELEASE_DIR:-target/${TARGET}/release}"

echo "=== Déploiement dbus-mqtt-venus sur Venus OS ${GX_IP} (${TARGET}, ${RELEASE_DIR}) ==="

if [ ! -f "${RELEASE_DIR}/dbus-mqtt-venus" ]; then
    echo "ERREUR: ${RELEASE_DIR}/dbus-mqtt-venus introuvable."
    echo "Lancer d'abord: make build-venus-arm (ou directement: make install-venus)"
    exit 1
fi

# Ouvre la connexion SSH maîtresse (une seule demande de mot de passe)
echo "Connexion SSH..."
ssh ${SSH_OPTS} -fN "${GX_SSH}"

echo "1. Création des répertoires sur le GX..."
ssh ${SSH_OPTS} "${GX_SSH}" "mkdir -p ${INSTALL_DIR} ${SERVICE_DIR}/dbus-mqtt-venus"

echo "2. Arrêt du service dbus-mqtt-venus avant mise à jour du binaire..."
ssh ${SSH_OPTS} "${GX_SSH}" "
    if [ -e ${ACTIVE_DIR}/dbus-mqtt-venus ]; then
        svc -d ${ACTIVE_DIR}/dbus-mqtt-venus 2>/dev/null || true
        sleep 1
        echo '   service dbus-mqtt-venus stoppé'
    fi
"

echo "3. Suppression de daly-bms-server s'il est présent (ne doit pas tourner sur le NanoPi)..."
ssh ${SSH_OPTS} "${GX_SSH}" "
    if [ -L ${ACTIVE_DIR}/daly-bms-server ]; then
        svc -d ${ACTIVE_DIR}/daly-bms-server 2>/dev/null || true
        rm -f ${ACTIVE_DIR}/daly-bms-server
        echo '   symlink /service/daly-bms-server supprimé'
    fi
    rm -f ${INSTALL_DIR}/daly-bms-server
    rm -rf ${SERVICE_DIR}/daly-bms-server
    echo '   daly-bms-server retiré du NanoPi'
"

echo "4. Copie du binaire dbus-mqtt-venus..."
scp ${SCP_OPTS} "${RELEASE_DIR}/dbus-mqtt-venus" "${GX_SSH}:${INSTALL_DIR}/"
ssh ${SSH_OPTS} "${GX_SSH}" "chmod +x ${INSTALL_DIR}/dbus-mqtt-venus"

echo "5. Copie de la configuration..."
if ! ssh ${SSH_OPTS} "${GX_SSH}" "test -f ${INSTALL_DIR}/config.toml" 2>/dev/null; then
    scp ${SCP_OPTS} "nanoPi/config-nanopi.toml" "${GX_SSH}:${INSTALL_DIR}/config.toml"
    echo "   config.toml copié (éditer ${INSTALL_DIR}/config.toml si nécessaire)"
else
    echo "   config.toml existant conservé"
fi

echo "6. Installation du run script daemontools (+ journal multilog)..."
ssh ${SSH_OPTS} "${GX_SSH}" "mkdir -p ${SERVICE_DIR}/dbus-mqtt-venus/log"
scp ${SCP_OPTS} "nanoPi/sv/dbus-mqtt-venus/run" "${GX_SSH}:${SERVICE_DIR}/dbus-mqtt-venus/run"
scp ${SCP_OPTS} "nanoPi/sv/dbus-mqtt-venus/log/run" "${GX_SSH}:${SERVICE_DIR}/dbus-mqtt-venus/log/run"
ssh ${SSH_OPTS} "${GX_SSH}" "chmod +x ${SERVICE_DIR}/dbus-mqtt-venus/run ${SERVICE_DIR}/dbus-mqtt-venus/log/run"

echo "7. Nettoyage ancien service daly-bms-venus (ancien nom)..."
ssh ${SSH_OPTS} "${GX_SSH}" "
    # Supprimer l'ancien symlink dangling daly-bms-venus
    if [ -L ${ACTIVE_DIR}/daly-bms-venus ]; then
        svc -d ${ACTIVE_DIR}/daly-bms-venus 2>/dev/null || true
        rm -f ${ACTIVE_DIR}/daly-bms-venus
        echo '   symlink daly-bms-venus supprimé'
    fi
    rm -rf ${SERVICE_DIR}/daly-bms-venus
"

echo "8. Activation / redémarrage du service..."
ssh ${SSH_OPTS} "${GX_SSH}" "
    if [ ! -L ${ACTIVE_DIR}/dbus-mqtt-venus ] && [ ! -d ${ACTIVE_DIR}/dbus-mqtt-venus ]; then
        ln -sf ${SERVICE_DIR}/dbus-mqtt-venus ${ACTIVE_DIR}/dbus-mqtt-venus
        echo '   dbus-mqtt-venus activé'
    else
        svc -u ${ACTIVE_DIR}/dbus-mqtt-venus
        echo '   dbus-mqtt-venus redémarré'
    fi
    sleep 2
    svstat ${ACTIVE_DIR}/dbus-mqtt-venus
"

echo "9. Persistance boot via /data/rc.local..."
ssh ${SSH_OPTS} "${GX_SSH}" "
    RC_LOCAL='/data/rc.local'
    # Test d'existence : un 'ln -sf' sur un lien déjà présent créerait un lien
    # récursif DANS /data/etc/sv/dbus-mqtt-venus/ au lieu de remplacer le lien.
    RC_LINE='[ -e /service/dbus-mqtt-venus ] || ln -s /data/etc/sv/dbus-mqtt-venus /service/dbus-mqtt-venus'

    # Créer rc.local s'il n'existe pas
    if [ ! -f \"\${RC_LOCAL}\" ]; then
        echo '#!/bin/sh' > \"\${RC_LOCAL}\"
        chmod +x \"\${RC_LOCAL}\"
        echo '   /data/rc.local créé'
    fi

    # Retirer toute ancienne entrée daly-bms-venus ou dbus-mqtt-venus
    sed -i '/daly-bms-venus/d' \"\${RC_LOCAL}\"
    sed -i '/dbus-mqtt-venus/d' \"\${RC_LOCAL}\"

    # Ajouter la ligne de persistance
    echo \"\${RC_LINE}\" >> \"\${RC_LOCAL}\"
    echo '   entrée ajoutée dans /data/rc.local :'
    cat \"\${RC_LOCAL}\"
"

echo ""
echo "=== Déploiement terminé ! ==="
echo ""
echo "Vérification D-Bus :"
echo "  ssh ${GX_SSH} 'dbus -y com.victronenergy.battery.mqtt_1 /Soc GetValue'"
echo "  ssh ${GX_SSH} 'dbus -y com.victronenergy.battery.mqtt_2 /Soc GetValue'"
