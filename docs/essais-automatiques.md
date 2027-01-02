# Essais automatiques

GitHub lance tous les essais à chaque envoi, sur n'importe quelle branche : `.github/workflows/essais.yml`.
Résultats : onglet **Actions** du dépôt. Un échec envoie un courriel à l'auteur de l'envoi.

| Groupe | Ce qui est essayé |
|---|---|
| Rust (12 parties, en parallèle) | `cargo test --locked` de chaque espace de travail, sur un processeur ARM comme celui du Pi5 |
| Interface | application et automatismes : types, essais, construction, poids des pages ; `contrat.json` à jour |
| Python et scripts | ponts HomeKit, passerelle BLE, pare-feu ; syntaxe de tous les scripts shell |
| Composants | liste des composants extérieurs, et refus d'un composant ajouté avec une faille connue |
| **Tout est vert** | réussi si tous les autres le sont ; le seul résultat à exiger |

## Envoyer

1. Envoyer d'abord sur la branche de travail : `git push origin HEAD:feat/maison`.
2. Attendre « Tout est vert ».
3. Envoyer le même commit sur la branche principale : `git push origin HEAD:main`.

GitHub peut refuser lui-même un commit non vert sur `main` : *Settings → Rules → Rulesets → New branch ruleset*, branche
par défaut, *Require status checks to pass*, résultat `Tout est vert`. Ce réglage se fait avec le compte du propriétaire.

## Composants et failles

`scripts/composants.py` compare les fichiers de verrouillage du commit à ceux d'avant, avec les avis publiés sur
[osv.dev](https://osv.dev).

- Refusé : une faille qu'aucune version de ce composant n'avait avant l'envoi. Un avis publié depuis sur un composant déjà
  là ne bloque pas.
- Les failles déjà présentes sont comptées, pas nommées : les journaux sont publics. Pour les voir, sur un poste avec
  [osv-scanner](https://github.com/google/osv-scanner/releases) :
  `OSV=<osv-scanner> python scripts/composants.py --avant HEAD --detail`.
- La liste complète (`composants.csv`) est jointe à chaque passage, 90 jours.

## Ce qui reste à lancer à la main

- Le banc de l'application dans un vrai navigateur (`scripts/maison-bench`), et les bancs des autres pages.
- Le micrologiciel ESP32 pour sa vraie cible : seules ses parties communes sont essayées.
- Les compilations du Pi5, qui relancent les essais avant chaque installation (`docs/deploiement-exploitation.md`).

## Ajouter une partie

Une ligne dans `matrix.include` : `nom`, `dossier`, `paquets` si la compilation demande une bibliothèque du système, et
`preparer` pour une commande à lancer avant (la passerelle Matter y corrige ses bibliothèques).
Les actions sont désignées par leur empreinte, jamais par un nom de version. Aucun secret dans ce fichier.
