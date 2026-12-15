#!/bin/sh
# Préparation des adaptateurs Bluetooth pour ble-gateway, lancée en root avant la passerelle
# (ExecStartPre=+ de ble-gateway.service ; relancée avec elle si bluetooth.service redémarre).
#
# 1. Débloque rfkill pour les adaptateurs Bluetooth (un dongle USB arrive bloqué).
# 2. Retire le PHY LE Coded du balayage : les portes émettent en 1M, et le noyau réserve au Coded
#    une fenêtre trois fois plus longue qu'au 1M (hci_le_set_ext_scan_param_sync). bluetoothd
#    remet le Coded à chaque redémarrage, d'où ce réglage à chaque démarrage de la passerelle.
# Ne touche à aucun autre réglage ; n'échoue jamais (la passerelle démarre quand même).

# btmgmt (BlueZ 5.82) reste bloqué si son entrée standard est /dev/null, ce que systemd lui
# donne : il faut un tube (même vide). timeout borne chaque appel.
mgmt() {
	: | timeout 10 btmgmt "$@"
}

for r in /sys/class/rfkill/rfkill*; do
	[ -r "$r/type" ] || continue
	if [ "$(cat "$r/type")" = bluetooth ] && [ "$(cat "$r/soft")" = 1 ]; then
		echo 0 > "$r/soft" && echo "rfkill : $(cat "$r/name") débloqué"
	fi
done

for idx in $(mgmt info 2>/dev/null | sed -n 's/^hci\([0-9][0-9]*\):[[:space:]]*Primary controller.*/\1/p'); do
	sel=$(mgmt --index "$idx" phy 2>/dev/null | sed -n 's/^Selected phys: //p')
	case " $sel " in
	*" LECODEDRX "* | *" LECODEDTX "*)
		new=$(printf '%s\n' $sel | grep -v '^LECODED' | tr '\n' ' ')
		if mgmt --index "$idx" phy $new >/dev/null 2>&1; then
			echo "hci$idx : PHY LE Coded retiré du balayage"
		else
			echo "hci$idx : retrait du PHY LE Coded impossible"
		fi
		;;
	esac
done
exit 0
