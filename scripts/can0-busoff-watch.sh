#!/bin/bash
# Surveille can0 et relance l'interface après un bus-off.
#
# Le dongle SH-C31G (gs_usb) refuse `restart-ms` : après un bus-off, l'interface
# reste muette jusqu'à un down/up. Un bus-off n'est possible que lorsque le Pi5
# émet ([bms_can] transmit = true) ; en écoute seule, ce script ne fait rien.
# La relance passe par can0-listen.service, qui réapplique le mode configuré
# (/etc/daly-bms/can0.env). Chaque relance est journalisée (journalctl -t can0-busoff-watch).
#
# Installé par scripts/deploy-pi5.sh dans /usr/local/bin, lancé par
# contrib/can0-busoff-watch.service.

set -u
while true; do
    if ip -details link show can0 2>/dev/null | grep -q 'state BUS-OFF'; then
        logger -t can0-busoff-watch "can0 en BUS-OFF — relance de l'interface"
        systemctl restart can0-listen.service \
            || logger -t can0-busoff-watch "échec de la relance de can0-listen.service"
        sleep 10
    fi
    sleep 5
done
