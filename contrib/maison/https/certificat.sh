#!/bin/sh
# Certificat de l'adresse sécurisée (docs/dashboards/ecrans/13-plus-recherche-telephone.md § 5).
#
#   sudo sh certificat.sh <dossier> <adresse IP du Pi5> <nom du Pi5, avec .local>
#
# Crée l'autorité de la maison, une seule fois, puis le certificat du Pi5, à refaire avant son échéance (800 jours :
# un téléphone refuse au-delà de 825). Les téléphones n'ont rien à refaire tant que l'autorité ne change pas : elle dure
# dix ans. Elle ne vaut que pour cette adresse et ce nom : même sa clé volée, elle ne peut imiter aucun autre site.
set -eu
umask 077
D=${1:?dossier}; IP=${2:?adresse IP}; NOM=${3:?nom}
mkdir -p "$D"; cd "$D"
C=$(mktemp ./certificat.XXXXXX); trap 'rm -f "$C" demande.csr' EXIT
cat > "$C" <<F
[req]
prompt = no
distinguished_name = nom
[nom]
CN = Maison Santuario
[autorite]
basicConstraints = critical, CA:TRUE, pathlen:0
keyUsage = critical, keyCertSign, cRLSign
subjectKeyIdentifier = hash
nameConstraints = critical, permitted;IP:$IP/255.255.255.255, permitted;DNS:$NOM
[serveur]
basicConstraints = critical, CA:FALSE
keyUsage = critical, digitalSignature
extendedKeyUsage = serverAuth
subjectKeyIdentifier = hash
authorityKeyIdentifier = keyid
subjectAltName = IP:$IP, DNS:$NOM
F
neuve() { openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$1" 2>/dev/null; }
if [ ! -f autorite.key ]; then
  neuve autorite.key
  openssl req -x509 -new -sha256 -days 3650 -key autorite.key -config "$C" -extensions autorite -out autorite.crt
fi
neuve serveur.key.neuf
openssl req -new -sha256 -key serveur.key.neuf -config "$C" -out demande.csr
openssl x509 -req -sha256 -days 800 -in demande.csr -CA autorite.crt -CAkey autorite.key -set_serial "0x$(openssl rand -hex 15)" \
  -extfile "$C" -extensions serveur -out serveur.crt.neuf 2>/dev/null
openssl verify -x509_strict -purpose sslserver -CAfile autorite.crt -verify_ip "$IP" serveur.crt.neuf >/dev/null
openssl verify -x509_strict -purpose sslserver -CAfile autorite.crt -verify_hostname "$NOM" serveur.crt.neuf >/dev/null
mv serveur.key.neuf serveur.key; mv serveur.crt.neuf serveur.crt
# Le service lit son certificat ; la clé de l'autorité reste à root.
if [ "$(id -u)" = 0 ] && getent group santuario-maison >/dev/null; then
  chown root:santuario-maison . serveur.key autorite.crt serveur.crt; chmod 750 .; chmod 640 serveur.key autorite.crt serveur.crt
fi
echo "Certificat valable jusqu'au $(openssl x509 -in serveur.crt -noout -enddate | cut -d= -f2)"
