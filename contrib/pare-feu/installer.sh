#!/bin/sh
# Pi5, root : accès par appareil connu, en observation tant que l'écran Système n'a pas fermé.
# Retrait : sudo systemctl disable --now santuario-pare-feu.timer santuario-pare-feu.path; sudo nft delete table inet pare_feu
set -eu
cd "$(dirname "$0")"
install -m 755 santuario-pare-feu.py /usr/local/bin/santuario-pare-feu
for u in service timer path; do install -m 644 santuario-pare-feu.$u /etc/systemd/system/santuario-pare-feu.$u; done
systemctl daemon-reload
systemctl enable --now santuario-pare-feu.timer santuario-pare-feu.path 2>&1 | tail -1
systemctl start santuario-pare-feu.service
nft list chain inet pare_feu entree
