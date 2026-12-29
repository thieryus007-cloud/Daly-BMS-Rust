#!/usr/bin/env python3
"""Ajoute à `energie_jour` les jours d'avant le 22/12/2026 (docs/dashboards/02-donnees.md § 7 bis).

Deux sources :
- l'ancien historique de la maison, résumé par heure (`exporter-heures`, crates/metrics-store) ;
- Victron VRM, lu par son API avec un jeton posé dans un fichier.

Un jour qui porte déjà une mesure n'est jamais modifié. Sans `--ecrire`, le programme affiche les mois et s'arrête.

  sudo python3 importer-energie-passee.py --base /var/lib/santuario-maison/maison.db \
       --heures heures.tsv --jeton /etc/santuario-maison/vrm.jeton [--jours] [--ecrire]
"""
import argparse, collections, datetime as d, json, os, sqlite3, sys, time, urllib.request

API = 'https://vrmapi.victronenergy.com/v2'
DEBUT, FIN = d.date(2025, 11, 16), d.date(2026, 12, 21)
EAU, CLIM, DEPARTS, CHAMPS = 6, 1, (2, 3, 4, 5, 7, 8, 9, 10), (273, 288, 290, 291, 292)
ENTIER = 20  # heures relevées à partir desquelles un jour est entier
TROU = 6     # heures sans relevé au-delà desquelles la hausse d'un compteur n'est attribuée à aucun jour


def minuit(j):
    return int(d.datetime(j.year, j.month, j.day).timestamp())


def jour_de(ts):
    return d.datetime.fromtimestamp(ts).date()


def lire_vrm(jeton):
    """{jour: {code: kWh}} et {jour: [heures, min, max]} de la charge ; jours à l'heure du Pi5."""
    def lire(chemin):
        r = urllib.request.Request(API + chemin, headers={'X-Authorization': 'Token ' + jeton, 'User-Agent': 'santuario-maison'})
        with urllib.request.urlopen(r, timeout=60) as f:
            return json.load(f)
    site = lire(f"/users/{lire('/users/me')['user']['id']}/installations")['records'][0]['idSite']
    kwh, soc = collections.defaultdict(lambda: collections.defaultdict(float)), {}
    a = DEBUT
    while a <= FIN:
        b = min(a + d.timedelta(days=30), FIN)
        bornes = f'&interval=hours&start={minuit(a)}&end={minuit(b + d.timedelta(days=1)) - 1}'
        for code, l in lire(f'/installations/{site}/stats?type=kwh{bornes}')['records'].items():
            for x in l or []:
                kwh[jour_de(x[0] / 1000)][code] += x[1]
        for x in lire(f'/installations/{site}/stats?type=custom&attributeCodes[]=bs{bornes}')['records'].get('bs') or []:
            s = soc.setdefault(jour_de(x[0] / 1000), [0, 101.0, -1.0])
            s[0], s[1], s[2] = s[0] + 1, min(s[1], x[2]), max(s[2], x[3])
        a = b + d.timedelta(days=1)
    return kwh, soc


class Heures:
    """Résumés horaires : {série: {heure: (première, dernière, min, max, moyenne)}}, étiquettes « name » confondues."""

    def __init__(self, chemin):
        self.series = collections.defaultdict(dict)
        with open(chemin, encoding='utf-8') as f:
            for l in f:
                serie, h, *v = l.rstrip('\n').split('\t')
                mesure, _, etiquettes = serie.partition('{')
                e = json.loads('{' + etiquettes)
                cle = (mesure, e.get('address') or e.get('instance') or e.get('id') or '')
                self.series[cle].setdefault(int(h), tuple(map(float, v)))
        # L'irradiance a d'abord été enregistrée sans adresse.
        for h, v in self.series.pop(('irradiance_wm2', ''), {}).items():
            self.series[('irradiance_wm2', '0x05')].setdefault(h, v)

    def jour(self, mesure, n, j):
        s, a, b = self.series.get((mesure, str(n)), {}), minuit(j), minuit(j + d.timedelta(days=1))
        return [s[h] for h in range(a // 3600, b // 3600) if h in s]

    def extreme(self, mesure, n, j, rang, choix, entier=True):
        l = self.jour(mesure, n, j)
        return choix(x[rang] for x in l) if len(l) >= (ENTIER if entier else 1) else None

    def quantite(self, mesure, n, j):
        """Moyenne d'une puissance (W) × durée du jour, en kWh."""
        l = self.jour(mesure, n, j)
        duree = (minuit(j + d.timedelta(days=1)) - minuit(j)) / 3600
        return sum(x[4] for x in l) / len(l) * duree / 1000 if len(l) >= ENTIER else None

    def hausse(self, mesure, n, j):
        """Hausse d'un compteur cumulé. Une petite baisse est une reprise après coupure (le compteur repart de sa
        dernière sauvegarde) : rien à ajouter. Une chute de plus de moitié est une remise à zéro."""
        s, a, b = self.series.get((mesure, str(n)), {}), minuit(j) // 3600, minuit(j + d.timedelta(days=1)) // 3600
        if sum(h in s for h in range(a, b)) < ENTIER:
            return None
        avant = next((h for h in range(a - 1, a - TROU - 1, -1) if h in s), None)
        prec, dernier, total = (s[avant][1], avant, 0.0) if avant is not None else (None, None, 0.0)
        for h in (h for h in range(a, b) if h in s):
            for x in s[h][:2]:
                if prec is not None and h - dernier <= TROU:
                    total += x - prec if x >= prec else x if x < prec / 2 else 0
                prec, dernier = x, h
        return total


def valeurs(j, kwh, soc, m):
    """Valeurs d'un jour, ou `None` si sa consommation ou sa production n'est pas connue."""
    v, vrm = {}, kwh.get(j)
    k = (lambda *codes: sum(vrm.get(c, 0.0) for c in codes)) if vrm else (lambda *codes: None)
    s = soc.get(j)
    vrm_entier = bool(vrm and s and s[0] >= ENTIER)

    def meilleur(releve, *codes):
        """VRM s'il a le jour entier, sinon la plus grande des deux mesures ; zéro partout : pas de mesure."""
        return k(*codes) if vrm_entier else max(k(*codes) or 0, releve or 0) or None
    v['pv_kwh'] = meilleur(m.extreme('solar_yield_kwh', '', j, 3, max, entier=False), 'Pc', 'Pb', 'Pg')
    propre = m.quantite('house_power_w', '', j)
    if propre is None:
        propre = m.hausse('et112_energy_import_wh', '0x08', j)
        propre = propre / 1000 if propre else None
    v['maison_kwh'] = propre if propre is not None else k('Pc', 'Bc', 'Gc')
    if not v['maison_kwh'] or v['maison_kwh'] < 1 or v['pv_kwh'] is None:
        return None
    if propre is None:
        v['conso_vrm_jours'] = 1.0
    v['charge_kwh'] = meilleur(m.hausse('venus_shunt_energy_in_kwh', '', j), 'Pb', 'Gb')
    v['decharge_kwh'] = meilleur(m.hausse('venus_shunt_energy_out_kwh', '', j), 'Bc', 'Bg')
    v['reseau_kwh'] = k('Gc', 'Gb')
    v['eau_kwh'] = m.hausse('tasmota_energy_total_kwh', EAU, j)
    v['clim_kwh'] = m.hausse('tasmota_energy_total_kwh', CLIM, j)
    v['sans_detail_kwh'] = max(0.0, v['maison_kwh'] - (v['eau_kwh'] or 0) - (v['clim_kwh'] or 0))
    for n in DEPARTS:
        v[f'obj:tasmota:{n}_kwh'] = m.hausse('tasmota_energy_total_kwh', n, j)
    for n in CHAMPS:
        v[f'champ:{n}_kwh'] = m.extreme('venus_mppt_yield_today_kwh', n, j, 3, max)
    v['micro_kwh'] = m.quantite('pvinv_power_w', '', j)
    if s and s[0] >= ENTIER:
        v['soc_min_pct'], v['soc_max_pct'] = s[1], s[2]
    else:
        v['soc_min_pct'], v['soc_max_pct'] = m.extreme('venus_shunt_soc_percent', '', j, 2, min), m.extreme('venus_shunt_soc_percent', '', j, 3, max)
    v['ext_min_c'], v['ext_max_c'] = m.extreme('venus_temp_c', 1, j, 2, min), m.extreme('venus_temp_c', 1, j, 3, max)
    v['pointe_w'] = m.extreme('house_power_w', '', j, 3, max)
    v['ensoleillement_kwh_m2'] = m.quantite('irradiance_wm2', '0x05', j)
    return {c: x for c, x in v.items() if x is not None}


def tableau(jours):
    mois = collections.defaultdict(list)
    for j, v in sorted(jours.items()):
        mois[f'{j:%Y-%m}'].append(v)
    cles = ('pv_kwh', 'maison_kwh', 'charge_kwh', 'decharge_kwh', 'reseau_kwh', 'eau_kwh', 'clim_kwh', 'sans_detail_kwh', 'micro_kwh', 'conso_vrm_jours')
    print('mois     jours ' + ' '.join(f'{c.removesuffix("_kwh")[:9]:>9}' for c in cles) + '   soc min/max')
    for n, l in mois.items():
        s = [sum(v.get(c, 0) for v in l) for c in cles]
        bas, haut = min((v['soc_min_pct'] for v in l if 'soc_min_pct' in v), default=0), max((v['soc_max_pct'] for v in l if 'soc_max_pct' in v), default=0)
        print(f'{n}  {len(l):4} ' + ' '.join(f'{x:9.1f}' for x in s) + f'   {bas:.0f}/{haut:.0f}')


def main():
    p = argparse.ArgumentParser()
    p.add_argument('--base', required=True)
    p.add_argument('--heures', required=True)
    p.add_argument('--jeton', required=True)
    p.add_argument('--jours', action='store_true', help='affiche aussi chaque jour')
    p.add_argument('--ecrire', action='store_true')
    o = p.parse_args()
    with open(o.jeton, encoding='utf-8') as f:
        kwh, soc = lire_vrm(f.read().strip())
    m = Heures(o.heures)
    # Ouverte sans être créée : un chemin faux est une erreur, pas une base neuve.
    base = sqlite3.connect(f'file:{os.path.abspath(o.base)}?mode={"rw" if o.ecrire else "ro"}', uri=True, timeout=30)
    connus = {x for (x,) in base.execute('SELECT DISTINCT jour FROM energie_jour WHERE valeur IS NOT NULL')}
    jours, sans = {}, []
    for j in (DEBUT + d.timedelta(days=i) for i in range((FIN - DEBUT).days + 1)):
        if j.isoformat() in connus:
            continue
        v = valeurs(j, kwh, soc, m)
        if v:
            jours[j] = v
        else:
            sans.append(j.isoformat())
    if o.jours:
        for j, v in jours.items():
            print(j, json.dumps({c: round(x, 2) for c, x in v.items() if not c.startswith(('obj:', 'champ:'))}), soc.get(j, [0])[0])
    for j, v in jours.items():
        bilan = v.get('pv_kwh', 0) - v.get('charge_kwh', 0) + v.get('decharge_kwh', 0) + v.get('reseau_kwh', 0)
        if not 0.85 <= bilan / v['maison_kwh'] <= 1.6 and abs(bilan - v['maison_kwh']) > 2:
            print(f"à vérifier {j} : consommation {v['maison_kwh']:.1f}, bilan {bilan:.1f}, production {v.get('pv_kwh', 0):.1f} "
                  f"(relevé {m.extreme('solar_yield_kwh', '', j, 3, max, entier=False)}), charge {v.get('charge_kwh', 0):.1f}, décharge {v.get('decharge_kwh', 0):.1f}, "
                  f"heures VRM {soc.get(j, [0])[0]}, conso VRM {sum(kwh.get(j, {}).get(c, 0) for c in ('Pc', 'Bc', 'Gc')):.1f}")
    tableau(jours)
    print(f'{len(jours)} jours à ajouter ; sans relevé : {", ".join(sans) or "aucun"} ; déjà enregistrés : {len(connus)}')
    if o.ecrire and jours:
        t = int(time.time() * 1000)
        with base:
            base.executemany('INSERT OR REPLACE INTO energie_jour VALUES(?, ?, ?, ?)', [(j.isoformat(), c, x, t) for j, v in jours.items() for c, x in v.items()])
        print('enregistrés')


if __name__ == '__main__':
    sys.exit(main())
