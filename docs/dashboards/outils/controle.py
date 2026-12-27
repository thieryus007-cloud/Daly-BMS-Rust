#!/usr/bin/env python3
"""Contrôle des documents des tableaux de bord : sources, renvois, inventaire, secrets.

Lecture seule. Chaque source citée (« P:objet/cle », « D:/route#/pointeur », « HR: », « EM: »,
requêtes PromQL du § 7 de 02-donnees.md) est demandée à la maison et doit exister.

    python -X utf8 docs/dashboards/outils/controle.py            tout
    python -X utf8 docs/dashboards/outils/controle.py --local    sans réseau (renvois, liens, maquette, secrets)

Sort avec le code 1 si un contrôle échoue. À lancer avant chaque lot : une API qui a changé de
forme se voit ici, pas à l'écran.
"""
import concurrent.futures
import json
import pathlib
import re
import sys
import time
import urllib.parse
import urllib.request

RACINE = pathlib.Path(__file__).resolve().parents[1]          # docs/dashboards
DOCS = sorted(RACINE.rglob("*.md")) + [RACINE.parent / "PLAN-dashboards-maison.md"]
DOCS = [d for d in DOCS if d.exists()]
DEPOT = RACINE.parents[1]
AUTRES = [DEPOT / "scripts/maison-bench", DEPOT / "contrib/maison"]   # code et jeux d'essai, dès qu'ils existent
TEXTES = {".md", ".py", ".ts", ".tsx", ".rs", ".mjs", ".html", ".css", ".patch", ".toml", ".json", ".sh"}
HOTE = "http://192.168.1.141"
PORTS = {"D": 8080, "HR": 8092, "EM": 8081}
erreurs = []


def faute(doc, quoi):
    erreurs.append(f"{doc.relative_to(DEPOT).as_posix() if isinstance(doc, pathlib.Path) else doc} : {quoi}")


def publies():
    """Tout ce qui part dans le dépôt, public : documents, outils, code et jeux d'essai."""
    vus = [f for r in [RACINE] + [a for a in AUTRES if a.exists()] for f in r.rglob("*")] + [d for d in DOCS if d.parent != RACINE]
    ignores = {"node_modules", "target", "dist"}
    return sorted({f for f in vus if f.is_file() and f.suffix in TEXTES and not ignores & set(f.parts) and f.name != "package-lock.json"})


def lire(service, route):
    chemin, _, q = route.partition("?")
    url = f"{HOTE}:{PORTS[service]}{chemin}" + ("?" + urllib.parse.quote(q, safe="=&,") if q else "")
    with urllib.request.urlopen(url, timeout=12) as r:
        return json.load(r)


def pointer(doc, chemin):
    """Pointeur JSON ; « [cle=valeur] » choisit un élément d'une liste."""
    for m in [x for x in chemin.split("/") if x]:
        if m.startswith("["):
            cle, _, val = m[1:-1].partition("=")
            doc = next(x for x in doc if str(x.get(cle)) == val)
        elif isinstance(doc, list):
            doc = doc[int(m)]
        else:
            doc = doc[m]
    return doc


# ── Sans réseau ───────────────────────────────────────────────────────────────────────────


def sections(texte):
    return set(re.findall(r"^#{2,3} (\d+)\.? ", texte, re.M))


def renvois(texte):
    """(document cité, ou « 01 » à « 07 », ou None pour le document lui-même ; section). Suites comprises :
    « 02 § 1 à 4, § 7 et § 8 »."""
    motif = r"(?:((?:\d\d|PLAN)-[\w-]+\.md)[`)]* |(?<![\w.§-])(0[1-7]) )?§ (\d+)((?:(?:,| et|,? puis)?\s§ \d+| à \d+(?! (?:h|px|min|s|W|V|%|°C)\b))*)"
    for nom, num, n, suite in re.findall(motif, texte):
        vus = [int(n)]
        for sep, x in re.findall(r"(à|§) (\d+)", suite):
            vus += range(vus[-1] + 1, int(x) + 1) if sep == "à" else [int(x)]
        yield from ((nom or num or None, str(k)) for k in vus)


def controle_maquette(textes):
    """Écrans, fonctions de dessin et captures cités : ils existent dans la maquette."""
    html = (RACINE / "maquette/maquette.html").read_text(encoding="utf-8")
    ecrans = set(re.findall(r"^  (\w+): \(\) =>", html, re.M))
    fonctions = set(re.findall(r"^(?:function|const) (\w+)", html, re.M)) | {f"E.{e}" for e in ecrans}
    for d, t in textes.items():
        for groupe in re.findall(r"Maquette : ((?:`[\w.]+`[,\s]*)+)", t):
            for nom in re.findall(r"`([\w.]+)`", groupe):
                if nom not in fonctions:
                    faute(d, f"absent de la maquette : {nom}")
        for ligne in re.findall(r"^\| Maquette \| (.*) \|$", t, re.M):
            for nom in re.findall(r"`#(\w+)`", ligne):
                if nom not in ecrans:
                    faute(d, f"écran absent de la maquette : #{nom}")
            for nom in re.findall(r"`([a-z]+-[\w*-]+)`", ligne):
                if not list((RACINE / "maquette/captures").glob(nom + ".jpg")):
                    faute(d, f"capture absente : {nom}")


def controle_local():
    textes = {d: d.read_text(encoding="utf-8") for d in DOCS}
    par_nom = {d.name: t for d, t in textes.items()}
    for d, t in textes.items():
        for cible in re.findall(r"\]\(([^)#\s]+)(?:#[^)]*)?\)", t):
            if not cible.startswith(("http", "mailto")) and not (d.parent / cible).exists():
                faute(d, f"lien mort : {cible}")
        for nom, n in renvois(t):
            cible = t if nom is None else par_nom.get(nom) or next((x for f, x in textes.items() if f.parent == RACINE and f.name.startswith(nom + "-")), "")
            if n not in sections(cible):
                faute(d, f"section inconnue : {nom or ''} § {n}")
        for nom in re.findall(r"(?<![\w/-])((?:\d\d-)[\w-]+\.md)", t):
            if nom not in par_nom:
                faute(d, f"document cité mais absent : {nom}")
    controle_maquette(textes)
    interdits = {
        "adresse MAC": r"(?:[0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}",
        "12 chiffres hexadécimaux": r"(?<![0-9A-Fa-f-])(?=[0-9]*[A-Fa-f])[0-9A-Fa-f]{12}(?![0-9A-Fa-f])",
        "identifiant Bluetooth": r"ble:(?!0{8})[0-9A-Fa-f]{12}",
        "numéro de série Victron": r"\bHQ\d{4}[0-9A-Z]{4,}",
        "nom de disjoncteur (fin de MAC)": r"[Tt]ongou[ _][0-9A-Fa-f]{6}",
        "coordonnées": r"\b\d{2}[.,]\d{4,}\s*[,;/]\s*-?\d{1,3}[.,]\d{4,}",
        "mot de passe": r"(?i)(?:password|mot de passe|psk|token|jeton)\s*[=:]\s*[\"'][^\"']+",
    }
    for f in publies():
        if f == pathlib.Path(__file__).resolve():
            continue
        t = f.read_text(encoding="utf-8")
        if "maison-bench/donnees" in f.as_posix() and re.search(r"\b(?:192\.168|10\.\d+)\.\d+\.\d+", t):
            faute(f, "adresse du réseau local dans un jeu d'essai")
        for quoi, motif in interdits.items():
            for m in re.finditer(motif, t):
                faute(f, f"{quoi} : {m.group(0)[:4]}… (caractère {m.start()})")
    return textes


# ── Avec la maison ────────────────────────────────────────────────────────────────────────


def controle_reel(textes):
    tout = "\n".join(textes.values())
    points = {v["point"]: v for v in lire("HR", "/api/v1/socle/valeurs")["valeurs"]}
    registre = lire("HR", "/api/v1/socle/registre")["points"]
    objets = lire("HR", "/api/objets")
    objets = objets if isinstance(objets, list) else objets["objets"]

    for d, t in textes.items():
        for p in sorted(set(re.findall(r"`P:([^`]+)`", t))):
            if p not in points:
                faute(d, f"point inconnu : {p}")

    donnees = next(t for d, t in textes.items() if d.name == "02-donnees.md")
    for o in objets:
        cite = o["nom"] in donnees if o["id"].startswith("ble:") else f"`{o['id']}`" in donnees
        if not cite:
            faute("02-donnees.md", f"appareil oublié : {o['id'].split(':')[0]}:… {o['nom']}")
    # Rien de personnel ni de matériel tiré du registre.
    prives = {o["id"][4:] for o in objets if o["id"].startswith("ble:")}
    prives |= {o["nom"].split()[-1] for o in objets if o["id"] in ("matter:2", "matter:6")}
    for f in publies():
        t = f.read_text(encoding="utf-8")
        for x in prives:
            if x in t:
                faute(f, "nom privé ou identifiant Bluetooth présent")

    # Routes, puis pointeurs.
    refs = {}
    for d, t in textes.items():
        for s, route, pt in re.findall(r"`(D|HR|EM):(/[^`#\s]*)(?:#([^`\s]*(?: [^`]*)?))?`", t):
            refs.setdefault((s, route), []).append((d, pt))
    def charger(cle):
        debut = time.time()
        try:
            return cle, lire(*cle), time.time() - debut
        except Exception as e:                                    # noqa: BLE001 (rapporté tel quel)
            return cle, e, time.time() - debut
    with concurrent.futures.ThreadPoolExecutor(6) as ex:
        for cle, doc, _ in ex.map(charger, [k for k in refs if "…" not in k[1] and "<" not in k[1]]):
            for d, pt in refs[cle]:
                if isinstance(doc, Exception):
                    faute(d, f"route {cle[0]}:{cle[1]} : {doc}")
                    break
                try:
                    pointer(doc, pt or "")
                except (KeyError, StopIteration, IndexError, ValueError, TypeError, AttributeError):
                    faute(d, f"champ absent : {cle[0]}:{cle[1]}#{pt}")

    # Requêtes journalières du § 7.
    minuit = int(time.mktime(time.localtime()[:3] + (0, 0, 0, 0, 0, -1)))
    section7 = donnees.split("## 7. ")[1].split("\n## 8. ")[0]
    requetes = sorted({r.replace("[Ds", "[86400s") for r in re.findall(r"`((?:avg|max|min|quantile)_over_time\([^`]*\)|increase\([^`]*\))`", section7)})
    def promql(r):
        try:
            return r, lire("D", "/api/v1/query?query=" + r.replace("&", "%26") + f"&time={minuit}")["data"]["result"]
        except Exception as e:                                    # noqa: BLE001
            return r, e
    with concurrent.futures.ThreadPoolExecutor(4) as ex:
        for r, res in ex.map(promql, requetes):
            if isinstance(res, Exception) or not res:
                faute("02-donnees.md", f"requête sans résultat : {r} ({res})")
    print(f"{len(points)} points, {len(objets)} appareils, {len(refs)} routes, {sum(map(len, refs.values()))} champs, {len(requetes)} requêtes, {len(registre)} définitions ; {tout.count('`P:')} points cités")


if __name__ == "__main__":
    t = controle_local()
    if "--local" not in sys.argv:
        controle_reel(t)
    print("\n".join(sorted(set(erreurs))) or f"{len(DOCS)} documents : tout est conforme")
    sys.exit(bool(erreurs))
