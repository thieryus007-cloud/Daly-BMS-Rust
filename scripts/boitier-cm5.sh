#!/usr/bin/env bash
# Passage du CM5 d'un boîtier à l'autre (docs/PLAN-changement-boitier-cm5.md).
#
#   sudo boitier-cm5.sh ipcbox [--essai]     réglages de l'IPCBOX-CM5-A ; à lancer juste avant d'éteindre
#   sudo boitier-cm5.sh hat    [--essai]     réglages du HAT RS485 CAN (B), pour revenir à l'ancien boîtier
#   sudo boitier-cm5.sh demarrage [--annuler]  ordre de démarrage : heure juste, clé Bluetooth en hci1
#   sudo boitier-cm5.sh cable | wifi         adresse principale .141 sur le câble ETH0, ou sur le Wi-Fi
#        boitier-cm5.sh verifier             contrôles, sans rien changer
#
# Aucun redémarrage n'est fait ici. RACINE=<dossier> agit sur une copie (essais).
set -euo pipefail
RACINE=${RACINE:-}; ESSAI=${2:-}
BOOT=$RACINE/boot/firmware/config.txt; DALY=$RACINE/etc/daly-bms/config.toml; FSTAB=$RACINE/etc/fstab

basculer() {
  local vers=$1 suffixe; suffixe=bak-$(date +%Y%m%d-%H%M%S)-avant-$vers
  for f in "$BOOT" "$DALY" "$FSTAB"; do [ -f "$f" ] || { echo "absent : $f"; exit 1; }; done
  python3 - "$vers" "$suffixe" "$ESSAI" "$BOOT" "$DALY" "$FSTAB" <<'P'
import difflib, os, re, shutil, sys
vers, suffixe, essai, boot, daly, fstab = sys.argv[1:7]
# config.txt : ASCII et lignes de moins de 98 caractères, limite du chargeur.
DEBUT = "# --- boitier : debut ---"; FIN = "# --- boitier : fin ---"
BLOCS = {
"hat": """# HAT RS485 CAN (B) : can0 sur SPI0 (GPIO 25), double UART sur SPI1 (GPIO 24)
# RS485_0 = /dev/ttySC0, RS485_1 = /dev/ttySC1
dtparam=spi=on
dtoverlay=mcp2515-can0,oscillator=16000000,interrupt=25
dtoverlay=sc16is75x-spi,sc16is752,spi1-1cs,spi1-0,int_pin=24""",
"ipcbox": """# IPCBOX-CM5-A : CH0 = /dev/ttyAMA2, CH1 = /dev/ttyAMA3
# CH2 = /dev/ttyAMA4, CH3 = /dev/ttyAMA0, can0 sur SPI1 (GPIO 17)
# Jamais dtparam=spi=on ici : SPI0 prendrait les broches de CH1 et du ronfleur
dtoverlay=uart2-pi5
dtoverlay=uart3-pi5
dtoverlay=uart4-pi5
dtoverlay=uart0-pi5
dtoverlay=spi1-1cs
dtoverlay=mcp2515,spi1-0,oscillator=16000000,interrupt=17"""}
PORTS = {"/dev/ttySC0": "/dev/ttyAMA2", "/dev/ttySC1": "/dev/ttyAMA3"}
if vers == "hat": PORTS = {b: a for a, b in PORTS.items()}

def nouveau_boot(t):
    bloc = f"{DEBUT}\n{BLOCS[vers]}\n{FIN}"
    if DEBUT in t: return re.sub(re.escape(DEBUT) + r".*?" + re.escape(FIN), lambda _: bloc, t, flags=re.S)
    ancien = re.compile(r"(?:#[^\n]*(?:HAT RS485|SC16IS752)[^\n]*\n)*dtparam=spi=on\ndtoverlay=mcp2515-can0[^\n]*\ndtoverlay=sc16is75x-spi[^\n]*")
    if len(ancien.findall(t)) != 1: sys.exit("config.txt : bloc du HAT introuvable, rien n'est changé")
    return ancien.sub(lambda _: bloc, t)

def nouveau_daly(t):
    motif = r'^(port|rs485_port)(\s*=\s*)"(%s)"' % "|".join(map(re.escape, PORTS))
    deja = len(re.findall(r'^(?:port|rs485_port)\s*=\s*"(?:%s)"' % "|".join(map(re.escape, PORTS.values())), t, flags=re.M))
    t, n = re.subn(motif, lambda m: f'{m[1]}{m[2]}"{PORTS[m[3]]}"', t, flags=re.M)
    if n + deja != 2: sys.exit(f"config.toml : {n + deja} ports série reconnus au lieu de 2, rien n'est changé")
    return re.sub(r"# HAT RS485_0 \(avant[^\n]*", "# bus ATS / ET112 / irradiance", t)

def nouveau_fstab(t):
    # L'ancien NVMe ne doit pas être monté tout seul : un montage y rejouerait son journal, donc y écrirait.
    if vers == "ipcbox": return re.sub(r"^(?!#)(?=.*\s/(?:mnt/nvme|var/log/journal)\s)", "#nvme-attente# ", t, flags=re.M)
    return re.sub(r"^#nvme-attente# ", "", t, flags=re.M)

suite = []
for f, g in ((boot, nouveau_boot), (daly, nouveau_daly), (fstab, nouveau_fstab)):
    a = open(f, encoding="utf8", newline="").read(); suite.append((f, a, g(a)))
for f, a, b in suite:
    print(f"== {f} : " + ("inchangé" if a == b else "modifié"))
    if a != b: print("\n".join(l for l in difflib.unified_diff(a.split("\n"), b.split("\n"), lineterm="", n=0) if not l.startswith(("---", "+++", "@@"))))
if essai == "--essai": print("essai : rien n'est écrit"); sys.exit()
for f, a, b in suite:
    if a == b: continue
    shutil.copy2(f, f"{f}.{suffixe}"); s = os.stat(f)
    with open(f, "w", encoding="utf8", newline="") as o: o.write(b); o.flush(); os.fsync(o.fileno())
    os.chmod(f, s.st_mode & 0o7777)
print(f"écrit ; sauvegardes : *.{suffixe}")
P
  [ -n "$RACINE" ] || sync
}

# Sans pile d'horloge, le CM5 repart d'une date ancienne après une coupure : les programmes qui calculent
# sur l'heure attendent donc chrony, 90 s au plus. daly-bms n'attend jamais : il parle au GX.
# La radio interne et la clé USB prennent leur numéro par ordre d'arrivée : btusb n'est chargé qu'après la
# radio interne, pour garder hci0 = interne et hci1 = clé (matter-gateway désigne la clé par ce nom).
HEURE="home-rules energy-manager santuario-planificateur santuario-collecteur santuario-musique"
demarrage() {
  local s=/etc/systemd/system u
  if [ "$ESSAI" = --annuler ]; then
    systemctl disable -q bluetooth-ordre.service chrony-wait.service
    rm -f /etc/modprobe.d/bluetooth-ordre.conf $s/bluetooth-ordre.service $s/chrony-wait.service.d/delai.conf
    for u in $HEURE; do rm -f "$s/$u.service.d/heure.conf"; done
    systemctl daemon-reload; echo "ordre de démarrage d'origine, au prochain redémarrage"; return
  fi
  echo "blacklist btusb" > /etc/modprobe.d/bluetooth-ordre.conf
  cat > $s/bluetooth-ordre.service <<'U'
[Unit]
Description=Clé Bluetooth USB chargée après la radio interne (hci0 interne, hci1 clé)
Before=bluetooth.service ble-gateway.service matter-gateway.service

[Service]
Type=oneshot
RemainAfterExit=yes
# 10 s au plus pour la radio interne, puis 5 s pour la clé ; sans l'une ou l'autre, le démarrage continue.
ExecStart=/bin/sh -c 'attendre() { i=0; while [ ! -e /sys/class/bluetooth/$1 ] && [ $i -lt $2 ]; do sleep 0.2; i=$((i+1)); done; }; attendre hci0 50; modprobe btusb; attendre hci1 25; exit 0'

[Install]
WantedBy=multi-user.target
U
  mkdir -p $s/chrony-wait.service.d; printf '[Service]\nTimeoutStartSec=90\n' > $s/chrony-wait.service.d/delai.conf
  for u in $HEURE; do
    systemctl cat "$u.service" > /dev/null 2>&1 || { echo "absent : $u"; continue; }
    mkdir -p "$s/$u.service.d"; printf '[Unit]\nWants=time-sync.target\nAfter=time-sync.target\n' > "$s/$u.service.d/heure.conf"
  done
  systemctl daemon-reload; systemctl enable -q bluetooth-ordre.service chrony-wait.service
  echo "ordre de démarrage installé, au prochain redémarrage ; retour : boitier-cm5.sh demarrage --annuler"
}

# .141 est l'adresse que connaissent les appareils, les écrans et le certificat ; .142 est l'adresse de secours.
adresses() {
  local cable=$1 wifi=$2 metrique=$3
  nmcli con mod "Wired connection 1" ipv4.addresses "192.168.1.$cable/24" ipv4.route-metric "$metrique"
  nmcli con mod StarTh ipv4.addresses "192.168.1.$wifi/24"
  # Détaché : la liaison SSH qui lance la commande tombe pendant l'échange.
  systemd-run --quiet --collect sh -c 'sleep 1; nmcli con down StarTh; nmcli con up "Wired connection 1"; nmcli con up StarTh'
  echo "échange lancé : .$cable sur le câble, .$wifi sur le Wi-Fi ; se reconnecter dans 15 s"
}

verifier() {
  local ko=0; dire() { if [ "$1" = 0 ]; then echo "  ok   $2"; else echo "  NON  $2"; ko=$((ko + 1)); fi; }
  local ports; ports=$(sudo grep -hoE '^(port|rs485_port) *= *"/dev/tty[^"]+"' "$DALY" | grep -oE '/dev/[^"]+')
  echo "Matériel"; for p in $ports; do [ -c "$p" ]; dire $? "$p présent"; done
  ip link show can0 > /dev/null 2>&1; dire $? "can0 présent"
  tr ' ' '\n' < /proc/cmdline | grep -q '^console=ttyAMA10'; dire $? "console du système hors des ports RS485"
  hciconfig hci1 2> /dev/null | grep -q USB; dire $? "clé Bluetooth sur hci1"
  echo "  $(vcgencmd measure_temp), $(vcgencmd get_throttled) (0x0 attendu)"
  echo "Réseau"; for i in eth0 wlan0; do echo "  $i $(ip -br -4 addr show $i | awk '{print $2, $3}') lien $(cat /sys/class/net/$i/carrier 2> /dev/null || echo 0)"; done
  awk '/wlan0/ {print "  signal Wi-Fi " $4 " dBm (mieux que -65 attendu)"}' /proc/net/wireless; ping -c 2 -W 2 -q 192.168.1.1 > /dev/null; dire $? "routeur joignable"
  echo "Disque NVMe"; if ls /dev/nvme?n? > /dev/null 2>&1; then lsblk -dno NAME,MODEL,SIZE /dev/nvme?n?; mountpoint -q /mnt/nvme && echo "  monté" || echo "  vu, non monté"; else echo "  aucun disque vu"; dmesg 2> /dev/null | grep -iE '1000110000.pcie.*link' | tail -1 | sed 's/^/  /' || true; fi
  echo "Services"; local s; s=$(systemctl --failed --no-legend --plain | awk '{print $1}' | tr '\n' ' '); echo "  en échec : ${s:-aucun}"
  for u in mosquitto-broker daly-bms energy-manager home-rules matter-gateway ble-gateway santuario-maison santuario-musique go2rtc chrony; do systemctl is-active -q $u; dire $? "$u"; done
  echo "Bus RS485 (données de moins de 60 s)"
  python3 - <<'P' || ko=$((ko + 1))
import datetime, json, sys, urllib.request
def lire(u):
    try: return json.load(urllib.request.urlopen("http://127.0.0.1:8080/api/v1/" + u, timeout=5))
    except Exception as e: return {"erreur": str(e)}
ko = 0; maintenant = datetime.datetime.now(datetime.timezone.utc)
def ligne(bon, quoi):
    global ko; ko += not bon; print(("  ok   " if bon else "  NON  ") + quoi)
l = lire("et112").get("et112", [])
for e in l:
    s = e.get("snapshot") or {}; t = s.get("timestamp"); age = (maintenant - datetime.datetime.fromisoformat(t[:19] + t[-6:])).total_seconds() if t else 9e9
    ligne(age < 60, f"{e['name']} {s.get('power_w', 0):.0f} W, {age:.0f} s")
ligne(len(l) == 3, f"{len(l)} compteurs ET112 sur 3")
for n in (1, 2, 3):
    v = (lire(f"bms/{n}/can/live").get("live") or {}); ligne(bool(v.get("cells_mv")) and v.get("voltage", 0) > 40, f"BMS {n} : {v.get('voltage', 0):.1f} V, {v.get('soc', 0):.1f} %")
sys.exit(1 if ko else 0)
P
  [ $ko = 0 ] && echo "Tout est conforme." || { echo "$ko point(s) à revoir."; return 1; }
}

case "${1:-}" in
  ipcbox | hat) basculer "$1" ;;
  demarrage) demarrage ;;
  cable) adresses 141 142 50 ;;
  wifi) adresses 142 141 200 ;;
  verifier) set +e; verifier ;;
  *) sed -n '2,11p' "$0"; exit 2 ;;
esac
