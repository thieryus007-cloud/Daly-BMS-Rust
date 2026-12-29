#!/bin/sh
# Pi5, une fois : Tailscale (paquet officiel) et son filtre. Ne connecte rien : voir docs/dashboards/01-architecture.md § 19.
# Retrait : sudo tailscale logout; sudo apt-get purge -y tailscale; sudo systemctl disable --now acces-tailscale;
#           sudo rm -f /etc/acces-tailscale.nft /etc/systemd/system/acces-tailscale.service /etc/apt/sources.list.d/tailscale.list; sudo nft delete table inet acces_tailscale
set -eu
cd "$(dirname "$0")"
install -m 644 acces-tailscale.nft /etc/acces-tailscale.nft
nft -c -f /etc/acces-tailscale.nft
install -m 644 acces-tailscale.service /etc/systemd/system/acces-tailscale.service
systemctl daemon-reload
systemctl enable --now acces-tailscale 2>&1 | tail -1
S=https://pkgs.tailscale.com/stable/debian/$(. /etc/os-release; echo "$VERSION_CODENAME")
curl -fsS -o /usr/share/keyrings/tailscale-archive-keyring.gpg "$S.noarmor.gpg"
curl -fsS -o /etc/apt/sources.list.d/tailscale.list "$S.tailscale-keyring.list"
apt-get update -qq -o Dir::Etc::sourcelist=sources.list.d/tailscale.list -o Dir::Etc::sourceparts=- -o APT::Get::List-Cleanup=0
DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends tailscale > /tmp/tailscale-apt.txt 2>&1 || { tail -20 /tmp/tailscale-apt.txt; exit 1; }
tail -3 /tmp/tailscale-apt.txt
tailscale version | head -1
systemctl is-active acces-tailscale tailscaled
