#!/bin/sh
# Installation sur le Pi5 d'un binaire déjà compilé et testé dans ~/emmc-rust, avec les
# mêmes contrôles à chaque fois (un seul script, des paramètres, au lieu d'un script écrit
# pour chaque changement).
#
#   sh installer-binaire-pi5.sh <service> <commit> <suffixe> [--ui] [--essai]
#
# service : home-rules | daly-bms-server | santuario-planificateur | santuario-mcp | energy-manager
#           | santuario-musique | santuario-maison | santuario-radars
# commit  : celui que la construction a écrit dans SOURCE-COMMIT (refus s'il diffère, ou si le
#           binaire est plus ancien que ce fichier : construction pas faite ou échouée).
# suffixe : nom des sauvegardes, *.bak-AAAAMMJJ-<suffixe> ; refus si l'une existe déjà (une
#           sauvegarde n'est jamais écrasée). Une fois la nouvelle version vérifiée (service
#           actif, empreinte, santé), seule cette sauvegarde est gardée pour chaque fichier.
# --ui    : installe aussi l'interface : ~/emmc-rust/hr-ui (home-rules) ou ~/emmc-rust/maison-ui
#           (santuario-maison) ; refusé pour les autres services.
# --essai : contrôles et affichage de ce qui serait fait, sans rien changer.
#
# Refus si la bouilloire chauffe (≥ 100 W) ou si le lave-linge tourne (≥ 10 W) quand
# home-rules, daly-bms-server (energy-manager redémarre avec lui) ou energy-manager
# redémarre. Relève les PID avant et après (seul le service installé, et energy-manager
# avec daly-bms-server, doivent changer), l'empreinte, les avertissements du journal
# (identifiants filtrés) et l'état de santé quand le service en publie un.
# Ne touche à aucune configuration et ne lance jamais deploy-pi5.sh.
set -eu
S=$HOME/emmc-rust
SERVICE=${1:?service}
R=${2:?commit}
X=${3:?suffixe}
shift 3
UI=0
ESSAI=0
for a in "$@"; do
  case $a in
    --ui) UI=1 ;;
    --essai) ESSAI=1 ;;
    *) echo "option inconnue : $a"; exit 2 ;;
  esac
done
D=$(date +%Y%m%d)
SANTE=""
code=200
GARDE=1
case $SERVICE in
  home-rules)
    CONSTRUIT=$S/target/release/home-rules; SRC=$S/src/SOURCE-COMMIT; UNITE=home-rules
    SANTE=http://127.0.0.1:8092/api/sante ;;
  daly-bms-server)
    CONSTRUIT=$S/target-dbs/release/daly-bms-server; SRC=$S/src-dbs/SOURCE-COMMIT; UNITE=daly-bms
    SANTE=http://127.0.0.1:8080/api/v1/system/status ;;
  energy-manager)
    CONSTRUIT=$S/target-em/release/energy-manager; SRC=$S/em/SOURCE-COMMIT; UNITE=energy-manager ;;
  santuario-planificateur)
    CONSTRUIT=$S/target-plan/release/santuario-planificateur; SRC=$S/src-plan/planificateur/SOURCE-COMMIT
    UNITE=santuario-planificateur; GARDE=0 ;;
  santuario-mcp)
    CONSTRUIT=$S/target-mcp/release/santuario-mcp; SRC=$S/src-mcp/SOURCE-COMMIT; UNITE=santuario-mcp; GARDE=0 ;;
  santuario-musique)
    CONSTRUIT=$S/target-musique/release/santuario-musique; SRC=$S/src-musique/SOURCE-COMMIT
    UNITE=santuario-musique; GARDE=0 ;;
  santuario-maison)
    CONSTRUIT=$S/target-maison/release/santuario-maison; SRC=$S/src-maison/SOURCE-COMMIT
    UNITE=santuario-maison; GARDE=0
    SANTE=http://127.0.0.1:8100/api/v1/maison/etat ;;
  santuario-radars)
    CONSTRUIT=$S/target-radars/release/santuario-radars; SRC=$S/src-radars/SOURCE-COMMIT
    UNITE=santuario-radars; GARDE=0
    SANTE=http://127.0.0.1:8102/api/sante ;;
  *) echo "service inconnu : $SERVICE"; exit 2 ;;
esac
BIN=/usr/local/bin/$SERVICE
case $SERVICE in
  home-rules) U=/usr/local/share/home-rules/ui; NEUVE=$S/hr-ui; PORT=8092; PAGES="/ /programmes/ /socle/barre.js" ;;
  santuario-maison) U=/usr/local/share/santuario-maison/ui; NEUVE=$S/maison-ui; PORT=8100; PAGES="/ /socle/design-tokens.css" ;;
  *) if [ $UI = 1 ]; then echo "--ui : home-rules ou santuario-maison"; exit 2; fi ;;
esac
B=bak-$D-$X

pids() {
  for s in daly-bms energy-manager mosquitto-broker ble-gateway matter-gateway home-rules santuario-mcp santuario-collecteur santuario-planificateur santuario-musique santuario-maison santuario-radars; do
    printf "%s=%s " $s "$(systemctl show -p MainPID --value $s)"
  done
  echo
}
puissance() {
  curl -s -m 5 http://127.0.0.1:8092/api/objets | python3 -c "
import json, sys
o = [x for x in json.load(sys.stdin) if x['id'] == sys.argv[1]]
print((o[0]['etat'].get('power_w') or 0) if o else 0)" "$1"
}

# Anciennes sauvegardes du fichier $1 : toutes sauf $1.$B. Rien si celle-ci manque.
anciennes() {
  sudo test -e "$1.$B" || [ $ESSAI = 1 ] || return 0
  for v in $(sudo sh -c 'ls -1d "$1".bak-* 2>/dev/null' sh "$1"); do
    [ "$v" = "$1.$B" ] || echo "$v"
  done
}

# ── Contrôles ────────────────────────────────────────────────────────────────────────────
test -x "$CONSTRUIT" || { echo "binaire absent : $CONSTRUIT"; exit 3; }
test -f "$SRC" || { echo "SOURCE-COMMIT absent : $SRC"; exit 3; }
test "$(cat "$SRC")" = "$R" || { echo "SOURCE-COMMIT = $(cat "$SRC"), attendu $R"; exit 3; }
test "$CONSTRUIT" -nt "$SRC" || { echo "binaire plus ancien que SOURCE-COMMIT : construction à refaire"; exit 3; }
ECRITES="$BIN.$B"
[ "$SERVICE" = home-rules ] && ECRITES="$ECRITES /var/lib/home-rules/lieux.json.$B /var/lib/home-rules/home-rules.db.$B"
[ $UI = 1 ] && ECRITES="$ECRITES $U.$B"
for f in $ECRITES; do
  test ! -e "$f" || { echo "sauvegarde déjà présente : $f (changer le suffixe)"; exit 3; }
done
if [ $UI = 1 ]; then
  test -f $NEUVE/index.html -a -d $NEUVE/assets || { echo "interface incomplète : $NEUVE"; exit 3; }
  test "$SERVICE" != home-rules -o -d $NEUVE/programmes || { echo "interface incomplète : $NEUVE/programmes"; exit 3; }
fi
if [ $GARDE = 1 ]; then
  p=$(puissance matter:21); l=$(puissance matter:3)
  echo "bouilloire : $p W ; lave-linge : $l W"
  python3 -c "import sys; sys.exit(0 if float(sys.argv[1]) < 100 else 1)" "$p" || { echo "bouilloire en chauffe : installation reportée"; exit 4; }
  python3 -c "import sys; sys.exit(0 if float(sys.argv[1]) < 10 else 1)" "$l" || { echo "lave-linge en marche : installation reportée"; exit 4; }
fi
echo "service $SERVICE ($UNITE) : $(sha256sum "$BIN" | cut -c1-16) → $(sha256sum "$CONSTRUIT" | cut -c1-16) (commit $R)"
echo "sauvegardes : *.$B$( [ "$SERVICE" = home-rules ] && echo " (binaire, lieux.json, home-rules.db$( [ $UI = 1 ] && echo ", interface"))")"
if [ $ESSAI = 1 ]; then
  for f in $ECRITES; do anciennes "${f%.$B}" | sed 's/^/serait effacée après vérification : /'; done
  echo "essai : rien n'est changé"; exit 0
fi

# ── Installation ─────────────────────────────────────────────────────────────────────────
echo "avant : $(pids)"
sudo cp -a "$BIN" "$BIN.$B"
if [ "$SERVICE" = home-rules ]; then
  sudo cp -a /var/lib/home-rules/lieux.json /var/lib/home-rules/lieux.json.$B
  sudo python3 -c "import sqlite3, sys; s=sqlite3.connect('file:/var/lib/home-rules/home-rules.db?mode=ro', uri=True); d=sqlite3.connect(sys.argv[1]); s.backup(d); d.close(); s.close()" /var/lib/home-rules/home-rules.db.$B
  sudo chown home-rules:home-rules /var/lib/home-rules/home-rules.db.$B
fi
debut=$(date +"%F %T")
if [ $UI = 1 ]; then
  sudo cp -a $U $U.$B
  sudo rm -rf $U.nouveau
  sudo cp -r $NEUVE $U.nouveau
  sudo chown -R root:root $U.nouveau
  sudo chmod -R u=rwX,go=rX $U.nouveau
  sudo rm -rf $U
  sudo mv $U.nouveau $U
fi
sudo install -m 755 "$CONSTRUIT" "$BIN"
sudo systemctl restart "$UNITE"
sleep 40
echo "après : $(pids)"
systemctl is-active "$UNITE"
[ "$UNITE" = daly-bms ] && systemctl is-active energy-manager
sha256sum "$BIN" | cut -c1-16
sudo journalctl -u "$UNITE" --since "$debut" -o cat --no-pager | grep -E "WARN|ERROR" \
  | grep -v -E "N/[0-9a-f]{12}|device=|portal|token|jeton|secret" | cut -c1-170 | tail -6 || true
if [ -n "$SANTE" ]; then
  code=$(curl -s -m 5 -o /dev/null -w "%{http_code}" "$SANTE" || true)
  echo "santé $SANTE : HTTP $code"
fi
if [ $UI = 1 ]; then
  for p in $PAGES; do curl -s -o /dev/null -w "$p HTTP %{http_code} %{size_download} o\n" "http://127.0.0.1:$PORT$p"; done
fi
echo "retour : sudo install -m 755 $BIN.$B $BIN && sudo systemctl restart $UNITE"

# ── Ménage : seule la sauvegarde de cette installation est gardée ────────────────────────
if [ "$code" = 200 ] && systemctl is-active -q "$UNITE" && sudo cmp -s "$CONSTRUIT" "$BIN"; then
  for f in $ECRITES; do
    for v in $(anciennes "${f%.$B}"); do sudo rm -rf -- "$v"; echo "effacée : $v"; done
  done
else
  echo "nouvelle version non vérifiée : anciennes sauvegardes gardées"
fi
