#!/usr/bin/env python3
"""Composants extérieurs du dépôt, et refus d'un envoi qui en ajoute un avec une faille connue.

    python3 scripts/composants.py --avant <commit> [--liste composants.csv] [--detail]

Lit les fichiers de verrouillage (Cargo.lock, package-lock.json, requirements.txt) du commit courant et de
<commit>, demande à osv-scanner (variable OSV, sinon le PATH) les avis publiés, et compare. Les failles déjà
présentes avant sont comptées, jamais détaillées : le journal est public. `--detail` les nomme, sur le poste.
Code 1 : une faille ajoutée. Code 2 : contrôle impossible.
"""
import argparse
import csv
import json
import os
import pathlib
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

VERROUS = ("Cargo.lock", "package-lock.json", "requirements.txt")
RACINE = pathlib.Path(__file__).resolve().parent.parent


def git(*a):
    return subprocess.run(["git", "-C", str(RACINE), *a], check=True, capture_output=True).stdout


def verrous(commit):
    noms = git("ls-tree", "-r", "--name-only", "-z", commit).decode().split("\0")
    return sorted(n for n in noms if n.rsplit("/", 1)[-1] in VERROUS)


def resultats(doc, racine):
    """[(fichier, écosystème, nom, version, [avis])] : un avis = ses identifiants réunis ; « non entretenu » n'est pas une faille."""
    for r in doc.get("results") or []:
        chemin = pathlib.Path(r["source"]["path"])
        fichier = chemin.resolve().relative_to(racine).as_posix()
        for p in r["packages"]:
            infos = {v["id"]: v for v in p.get("vulnerabilities") or []}
            avis = [min(g["ids"]) for g in p.get("groups") or [] if any(not non_entretenu(infos[i]) for i in g["ids"] if i in infos)]
            k = p["package"]
            yield fichier, k["ecosystem"], k["name"], k.get("version", ""), sorted(avis)


def non_entretenu(v):
    genres = [(a.get("database_specific") or {}).get("informational") for a in v.get("affected") or []]
    return bool(genres) and all(g in ("unmaintained", "notice") for g in genres)


def relever(commit):
    """Composants et avis d'un commit ; `SystemExit(2)` si l'outil n'a pas répondu."""
    with tempfile.TemporaryDirectory() as d:
        d = pathlib.Path(d).resolve()
        commande = [os.environ.get("OSV", "osv-scanner"), "scan", "source", "--format", "json", "--all-packages", "--output-file", str(d / "r.json")]
        for v in verrous(commit):
            (d / v).parent.mkdir(parents=True, exist_ok=True)
            (d / v).write_bytes(git("show", f"{commit}:{v}"))
            commande += ["-L", str(d / v)]
        # 1 : des failles existent ; au-delà, l'outil n'a pas pu répondre.
        fini = subprocess.run(commande, capture_output=True, text=True, encoding="utf-8", errors="replace")
        if fini.returncode not in (0, 1) or not (d / "r.json").exists():
            print(fini.stderr[-2000:], file=sys.stderr)
            sys.exit(2)
        return list(resultats(json.loads((d / "r.json").read_text(encoding="utf-8")), d))


def ajoutees(avant, apres):
    """Failles que le composant n'avait pas avant, quelle que soit sa version : une mise à jour partielle passe. Les deux
    relevés datent du même instant, donc un avis publié depuis sur un composant déjà là ne bloque pas l'envoi."""
    deja = {(e, n, a) for _, e, n, _, avis in avant for a in avis}
    return sorted({(f, n, v, a) for f, e, n, v, avis in apres for a in avis if (e, n, a) not in deja})


def main():
    a = argparse.ArgumentParser()
    a.add_argument("--avant", required=True)
    a.add_argument("--liste")
    a.add_argument("--detail", action="store_true")
    o = a.parse_args()
    etat = [[(v, git("rev-parse", f"{c}:{v}")) for v in verrous(c)] for c in ("HEAD", o.avant)]
    with ThreadPoolExecutor(2) as x:
        apres, avant = x.submit(relever, "HEAD"), etat[0] != etat[1] and x.submit(relever, o.avant)
    apres = apres.result()
    avant = avant.result() if avant else apres
    if not apres:
        print("aucun composant lu", file=sys.stderr)
        sys.exit(2)
    if o.liste:
        with open(o.liste, "w", newline="", encoding="utf-8") as f:
            e = csv.writer(f)
            e.writerow(["fichier", "ecosysteme", "composant", "version"])
            e.writerows(sorted({x[:4] for x in apres}))
    touches = {(e, n, v) for _, e, n, v, avis in apres if avis}
    bilan = f"{len({x[1:4] for x in apres})} composants dans {len({x[0] for x in apres})} fichiers ; {len(touches)} avec une faille connue."
    print(bilan)
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as f:
            f.write(bilan + "\n")
    if o.detail:
        for f, _, n, v, avis in sorted(apres):
            if avis:
                print(f"  {f} : {n} {v} : {', '.join(avis)}")
    neuves = ajoutees(avant, apres)
    for f, n, v, x in neuves:
        print(f"AJOUTÉ avec une faille connue : {n} {v} ({f}) : https://osv.dev/{x}")
    sys.exit(1 if neuves else 0)


if __name__ == "__main__":
    main()
