#!/usr/bin/python3
"""Accès au Pi5 par appareil connu (docs/dashboards/ecrans/11-systeme.md § 4).

Chaque minute, et à chaque choix fait sur l'écran Système :
  1. relève qui a ouvert une connexion vers le Pi5 (ensemble nftables « vus ») ;
  2. applique la politique choisie à l'écran ; l'écran ne donne que des identifiants, jamais une règle ;
  3. écrit ce que l'écran montre : aucun identifiant matériel n'en sort.

Modes : observation (tout passe, tout est noté) ; essai (fermé, rouvert seul à l'heure dite) ; ferme.
SSH (par clé) et DNS restent ouverts à tous : une erreur ici n'enferme personne dehors.
Secours : sudo nft delete table inet pare_feu
"""
import hashlib
import json
import os
import re
import socket
import subprocess
import sys
import time

MEMOIRE = os.path.join(os.environ.get("STATE_DIRECTORY", "/var/lib/santuario-pare-feu"), "appareils.json")
ETAT = os.path.join(os.environ.get("RUNTIME_DIRECTORY", "/run/santuario-pare-feu"), "etat.json")
POLITIQUE = os.path.join(os.environ.get("CREDENTIALS_DIRECTORY", "/var/lib/santuario-maison/reseau"), "politique")
MAC = re.compile(r"^([0-9a-f]{2}:){5}[0-9a-f]{2}$")
LIBRES = (22, 53)  # SSH, DNS
DUREE_VU_S = 2 * 86400
GARDES = 200  # appareils gardés en mémoire
SERVICES = {
    80: "Pages du Pi5", 445: "Partage de musique", 1883: "Messagerie interne", 3000: "Grafana", 8080: "Énergie et batteries",
    8081: "Règles d’énergie", 8092: "Automatismes", 8094: "Accès de Claude", 8098: "Musique", 8099: "Mises à jour des cartes",
    8100: "Application", 8443: "Application sécurisée", 9001: "Messagerie interne", 51827: "Maison d’Apple",
}


def ident(mac):
    return hashlib.sha256(("santuario:" + mac).encode()).hexdigest()[:10]


def lire_politique(texte):
    """Ce que l'écran demande, relu champ par champ : tout ce qui est douteux est ignoré."""
    try:
        p = json.loads(texte[:200_000])
    except ValueError:
        p = {}
    p = p if isinstance(p, dict) else {}
    mode = p.get("mode") if p.get("mode") in ("observation", "essai", "ferme") else "observation"
    jusqua = p.get("jusqua") if isinstance(p.get("jusqua"), int) else 0
    connus = p.get("connus")
    connus = {x for x in connus if isinstance(x, str) and re.fullmatch(r"[0-9a-f]{10}", x)} if isinstance(connus, list) else set()
    return mode, jusqua, connus


def decider(mode, jusqua, connus, maintenant):
    """Fermé ou non. Un essai dépassé se rouvre ; sans appareil connu, rien ne ferme."""
    if not connus:
        return False
    return mode == "ferme" or (mode == "essai" and maintenant < jusqua)


def regles(macs, ferme):
    macs = sorted(m for m in macs if MAC.match(m))
    elements = f"elements = {{ {', '.join(macs)} }}; " if macs else ""
    return f"""table inet pare_feu
delete table inet pare_feu
table inet pare_feu {{
	set connus {{ type ether_addr; {elements}}}
	set vus {{ type ether_addr . inet_service; flags dynamic,timeout; timeout {DUREE_VU_S}s; size 4096; }}
	chain entree {{
		type filter hook input priority -5; policy accept;
		iifname {{ "lo", "tailscale0" }} accept
		meta l4proto != tcp accept
		ct state established,related accept
		update @vus {{ ether saddr . tcp dport }}
		tcp dport {{ {', '.join(map(str, LIBRES))} }} accept
		ether saddr @connus accept
		counter {'drop' if ferme else 'accept'}
	}}
}}
"""


def vus(sortie, maintenant):
    """{mac: {port: heure de la dernière connexion}} d'après `nft -j list set`."""
    r = {}
    for x in json.loads(sortie or '{"nftables":[]}').get("nftables", []):
        for e in x.get("set", {}).get("elem", []):
            e = e.get("elem", e) if isinstance(e, dict) else {}
            mac, port = (e.get("val") or {}).get("concat", [None, None])
            if isinstance(mac, str) and MAC.match(mac) and isinstance(port, int):
                r.setdefault(mac, {})[port] = int(maintenant - (e.get("timeout", DUREE_VU_S) - e.get("expires", DUREE_VU_S)))
    return r


def memoriser(memoire, releve, ferme, connus, maintenant):
    """Ajoute le relevé ; garde les appareils connus et les derniers inconnus."""
    for mac, ports in releve.items():
        a = memoire.setdefault(mac, {"premier": min(ports.values()), "dernier": 0, "ports": {}})
        for port, quand in ports.items():
            a["ports"][str(port)] = max(quand, a["ports"].get(str(port), 0))
        a["dernier"] = max([a["dernier"], *ports.values()])
        if ferme and ident(mac) not in connus:
            refuses = [q for p, q in ports.items() if p not in LIBRES]
            if refuses:
                a["refuse"] = max(refuses)
    garder = sorted(memoire, key=lambda m: (ident(m) in connus, memoire[m]["dernier"]), reverse=True)[:GARDES]
    return {m: memoire[m] for m in garder}


def dire(mac, a, connus, presents):
    ports = sorted((int(p) for p in a["ports"] if int(p) not in LIBRES), key=lambda p: -a["ports"][str(p)])
    noms = list(dict.fromkeys(SERVICES.get(p, f"port {p}") for p in ports))
    return {
        "id": ident(mac), "connu": ident(mac) in connus, "adresse": a.get("adresse"), "nom_reseau": a.get("nom"),
        # Adresse matérielle tirée au sort : un téléphone ou un ordinateur récent.
        "privee": bool(int(mac[:2], 16) & 2), "present": mac in presents,
        "premier_ts": a["premier"] * 1000, "dernier_ts": a["dernier"] * 1000,
        "refuse_ts": a["refuse"] * 1000 if a.get("refuse") else None, "services": noms[:6],
    }


def lancer(*c, entree=None):
    return subprocess.run(c, input=entree, capture_output=True, text=True, timeout=20)


def nommer(adresse):
    """Nom donné par la box ou annoncé par l'appareil ; rien si personne ne le connaît."""
    try:
        nom = socket.gethostbyaddr(adresse)[0]
    except OSError:
        s = lancer("avahi-resolve-address", adresse)
        nom = s.stdout.split("\t")[1].strip() if s.returncode == 0 and "\t" in s.stdout else ""
    nom = re.sub(r"\.(local|localdomain|lan|home)$", "", nom)
    return nom[:60] if nom and nom != adresse else None


def ecrire(chemin, contenu, droits):
    neuf = chemin + ".neuf"
    with os.fdopen(os.open(neuf, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, droits), "w", encoding="utf-8") as f:
        json.dump(contenu, f, ensure_ascii=False)
    os.chmod(neuf, droits)
    os.replace(neuf, chemin)


def lire(chemin, defaut):
    try:
        with open(chemin, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return defaut


def principal():
    maintenant = int(time.time())
    try:
        with open(POLITIQUE, encoding="utf-8") as f:
            texte = f.read(200_001)
    except (OSError, ValueError):
        texte = ""
    mode, jusqua, connus = lire_politique(texte)
    ferme = decider(mode, jusqua, connus, maintenant)
    avant = lire(ETAT, {})

    s = lancer("nft", "-j", "list", "set", "inet", "pare_feu", "vus")
    en_place = s.returncode == 0
    memoire = memoriser(lire(MEMOIRE, {}), vus(s.stdout, maintenant) if en_place else {}, bool(avant.get("ferme")), connus, maintenant)

    presents, adresses = set(), {}
    for v in json.loads(lancer("ip", "-j", "neigh").stdout or "[]"):
        mac = v.get("lladdr", "")
        if MAC.match(mac) and "FAILED" not in v.get("state", []):
            if {"REACHABLE", "DELAY", "PROBE"} & set(v.get("state", [])):
                presents.add(mac)
            if ":" not in v["dst"]:
                adresses[mac] = v["dst"]
    a_nommer = 6  # une recherche de nom peut attendre : quelques-unes à la fois
    for mac, a in memoire.items():
        if mac in adresses:
            if a.get("adresse") != adresses[mac]:
                a["adresse"], a["nomme"] = adresses[mac], 0
            if a_nommer and maintenant - a.get("nomme", 0) > (86400 if a.get("nom") else 3600):
                a_nommer -= 1
                a["nomme"], a["nom"] = maintenant, nommer(a["adresse"]) or a.get("nom")

    voulu = regles([m for m in memoire if ident(m) in connus], ferme)
    marque = hashlib.sha256(voulu.encode()).hexdigest()[:16]
    erreur = None
    if not en_place or avant.get("marque") != marque:
        r = lancer("nft", "-f", "-", entree=voulu)
        erreur = None if r.returncode == 0 else "les règles n’ont pas pu être chargées"
        print(f"pare-feu : {'fermé' if ferme else 'ouvert, observation'}, {len(connus)} appareil(s) connu(s), rc={r.returncode} {r.stderr.strip()[:300]}")
    ecrire(MEMOIRE, memoire, 0o600)
    ecrire(ETAT, {
        "ts": maintenant * 1000, "mode": mode if ferme or mode == "observation" else "observation", "ferme": ferme if erreur is None else bool(avant.get("ferme")),
        "jusqua_ts": jusqua * 1000 if mode == "essai" and ferme else None, "essai_expire": mode == "essai" and not ferme, "erreur": erreur,
        "marque": marque if erreur is None else None,
        "appareils": [dire(m, a, connus, presents) for m, a in memoire.items() if any(int(p) not in LIBRES for p in a["ports"]) or ident(m) in connus],
    }, 0o644)
    return 0 if erreur is None else 1


if __name__ == "__main__":
    sys.exit(principal())
