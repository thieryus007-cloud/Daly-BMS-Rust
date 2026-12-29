#!/bin/sh
# Installe go2rtc sur le Pi5 : binaire publié et contrôlé, unité, configuration (docs/dashboards/05-cameras-portier.md § 3).
#   sudo sh installer.sh           la configuration /etc/go2rtc/go2rtc.yaml doit déjà exister
# Retour : sudo systemctl disable --now go2rtc
set -eu
VERSION=1.11.0
SHA256=876cb62cd9140e8bb21db02b4539d44aed5b565bc24996cb94f8b9e87ea035f0
ICI=$(cd "$(dirname "$0")" && pwd)
[ "$(id -u)" = 0 ] || { echo "à lancer avec sudo"; exit 1; }
[ -f /etc/go2rtc/go2rtc.yaml ] || { echo "/etc/go2rtc/go2rtc.yaml manque : partir de go2rtc.example.yaml"; exit 1; }
grep -q 'listen: *"127.0.0.1:' /etc/go2rtc/go2rtc.yaml || { echo "api.listen doit être sur 127.0.0.1"; exit 1; }
chown root:root /etc/go2rtc/go2rtc.yaml && chmod 600 /etc/go2rtc/go2rtc.yaml
if ! echo "$SHA256  /usr/local/bin/go2rtc" | sha256sum -c --status 2>/dev/null; then
  T=$(mktemp) && trap 'rm -f "$T"' EXIT
  curl -fsSL -m 120 -o "$T" "https://github.com/AlexxIT/go2rtc/releases/download/v$VERSION/go2rtc_linux_arm64"
  echo "$SHA256  $T" | sha256sum -c --status || { echo "empreinte inattendue : rien n'est installé"; exit 1; }
  install -m 755 "$T" /usr/local/bin/go2rtc
fi
install -m 644 "$ICI/go2rtc.service" /etc/systemd/system/go2rtc.service
systemctl daemon-reload && systemctl enable go2rtc && systemctl restart go2rtc
sleep 2
systemctl is-active go2rtc
curl -fsS -m 3 http://127.0.0.1:1984/api/streams > /dev/null && echo "répond en local"
ss -ltnH 'sport = :1984' | awk '{print $4}' | grep -qvE '^127\.0\.0\.1:' && { echo "ATTENTION : le port 1984 écoute ailleurs que sur 127.0.0.1"; systemctl disable --now go2rtc; exit 1; }
echo "port 1984 fermé au réseau"
