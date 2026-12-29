#!/usr/bin/env python3
"""Calculs de référence des tableaux de bord (docs/dashboards/02-donnees.md, § 5 à 7).

Lecture seule : interroge les API en service et affiche la synthèse que le service
`santuario-maison` doit produire. Sert à comparer (mêmes textes, mêmes nombres à 1 % près).

    python -X utf8 docs/dashboards/outils/reference_calculs.py               synthèse de l'instant
    python -X utf8 docs/dashboards/outils/reference_calculs.py --jour 2026-12-26   agrégats d'un jour
    python -X utf8 docs/dashboards/outils/reference_calculs.py --tests        cas de test, sans réseau

Banc d'essai : `MAISON` (http://127.0.0.1), `DECALAGE` (ajouté aux ports) et `HORLOGE` (ms Unix) visent le faux
amont et l'heure d'un jeu enregistré.
"""
import argparse
import datetime as dt
import json
import math
import os
import urllib.parse
import urllib.request

HOTE, DECALAGE = os.environ.get("MAISON", "http://192.168.1.141"), int(os.environ.get("DECALAGE", 0))
LAMPES = [2, 6, 7, 18, 19, 26]
INTERMITTENTS = {"matter:6"}  # souvent coupée à l'interrupteur : jamais une anomalie
PRESENCES = {12: "cantina", 13: "séjour 1", 14: "escalier 1", 10: "cuisine 2", 11: "salle de bain 2", 9: "chambre 2ᵉ étage",
             4: "escalier 2", 15: "cuisine 3", 16: "salle de bain 3", 17: "escalier 3"}
QUART = 900  # le planificateur date chaque quart d'heure par sa fin : [ts - QUART, ts[


def lire(port, chemin, **q):
    url = f"{HOTE}:{port + DECALAGE}{chemin}" + ("?" + urllib.parse.urlencode(q) if q else "")
    with urllib.request.urlopen(url, timeout=8) as r:
        return json.load(r)


def promql(expr, t):
    r = lire(8080, "/api/v1/query", query=expr, time=int(t))["data"]["result"]
    return float(r[0]["value"][1]) if r else None


def minuit(d):
    """Minuit local du jour `d` (secondes Unix) ; un jour de changement d'heure dure 23 ou 25 h."""
    return int(dt.datetime.combine(d, dt.time()).astimezone().timestamp())


# ── Calculs purs ──────────────────────────────────────────────────────────────────────────


def flux(solaire, maison, batterie):
    """Watts sur chaque liaison ; `batterie` > 0 en charge. Maison 100 % hors réseau : pas d'autre source."""
    sm = min(solaire, maison)
    sb = min(max(batterie, 0), solaire - sm)
    bm = maison - sm
    pertes = solaire + max(-batterie, 0) - maison - max(batterie, 0)
    return {"soleil_maison": sm, "soleil_batterie": sb, "batterie_maison": bm, "pertes": max(pertes, 0)}


def usages(maison, eau, clim, electro, froid):
    connus = [x or 0 for x in (eau, clim, electro, froid)]
    return dict(zip(("eau", "clim", "electro", "froid"), connus), autres=max(maison - sum(connus), 0))


def disponible(soc, solaire, maison, batterie, bridees, plan, maintenant):
    """Niveau d'énergie disponible, détail et heure de fin."""
    fut = [i for i, t in enumerate(plan["ts"]) if t > maintenant]
    ecrete = sum(plan["ecrete_w"][i] for i in fut[:12]) * 0.25
    mini = min((plan["soc_pct"][i] for i in fut[:96]), default=soc)
    if bridees >= 1 or (solaire >= maison and (ecrete >= 500 or (soc >= 95 and batterie >= -100))):
        fin = None
        for i in fut:
            if plan["pv_w"][i] < plan["conso_w"][i]:
                break
            fin = plan["ts"][i]
        return "abondante", f"jusqu’à {heure(fin)} environ" if fin else "pour le moment", fin
    if soc < 40:
        return "a_economiser", f"batterie à {soc:.0f} %", None
    if mini < 30:
        return "a_economiser", f"{mini:.0f} % prévus au plus bas", None
    return "suffisante", "le soleil suffit" if solaire >= maison else "sur la batterie", None


def pleine_et_bas(plan, soc, maintenant):
    fut = [i for i, t in enumerate(plan["ts"]) if maintenant < t <= maintenant + 86400]
    pleine = next((plan["ts"][i] for i in fut if plan["soc_pct"][i] >= 99), None) if soc < 98 else None
    i = min(fut, key=lambda k: plan["soc_pct"][k], default=None)
    haut = max(fut, key=lambda k: plan["soc_pct"][k], default=None)
    return pleine, (plan["soc_pct"][i], plan["ts"][i]) if i is not None else None, (plan["soc_pct"][haut], plan["ts"][haut]) if haut is not None else None


def production_restante(ts, pv_w, maintenant, minuit_suivant):
    """kWh attendus jusqu'à minuit ; le quart d'heure en cours compte pour ce qu'il en reste."""
    return sum(w * min(t - maintenant, QUART) for t, w in zip(ts, pv_w) if maintenant < t <= minuit_suivant) / 3600000


def heure(ts):
    return dt.datetime.fromtimestamp(ts).strftime("%H:%M")


def quand(ts, maintenant):
    """« vers 14:30 », « demain vers 09:45 »."""
    j = (dt.date.fromtimestamp(ts) - dt.date.fromtimestamp(maintenant)).days
    return ("demain " if j == 1 else "") + f"vers {heure(ts)}"


def phrase_energie(soc, solaire, maison, batterie, pleine, bas, haut, maintenant):
    if soc < 30:
        return f"Batterie à {soc:.0f} % : à économiser jusqu’au retour du soleil."
    if batterie > 100 and pleine and dt.date.fromtimestamp(pleine) == dt.date.fromtimestamp(maintenant):
        return f"La batterie se remplit : pleine vers {heure(pleine)}."
    if batterie > 100:
        return f"La batterie se remplit : {haut[0]:.0f} % attendus {quand(haut[1], maintenant)}." if haut and haut[0] > soc + 1 else "La batterie se remplit."
    if soc >= 97 and solaire >= maison:
        return "La batterie est pleine et le soleil couvre la maison."
    if solaire >= maison:
        return "Le soleil couvre toute la maison."
    if solaire >= 50:
        return f"Le soleil couvre {100 * solaire / maison:.0f} % de la maison."
    return f"La maison vit sur la batterie : au plus bas {bas[0]:.0f} % {quand(bas[1], maintenant)}." if bas else "La maison vit sur la batterie."


def titre(critiques, points, sources):
    """`points` : tout ce qui est à traiter ; `sources` : ceux qui sont des sources muettes."""
    if critiques:
        return "Une alarme critique." if critiques == 1 else f"{en_lettres(critiques).capitalize()} alarmes critiques."
    if points and points == sources:
        return "Une source ne répond plus." if sources == 1 else f"{en_lettres(sources).capitalize()} sources ne répondent plus."
    if points:
        return "Un point à regarder." if points == 1 else f"{en_lettres(points).capitalize()} points à regarder."
    return "Tout va bien."


def en_lettres(n, feminin=False):
    mots = ["aucun", "un", "deux", "trois", "quatre", "cinq", "six", "sept", "huit", "neuf", "dix"]
    if n < len(mots):
        return mots[n] + ("e" if feminin and n < 2 else "")
    return str(n)


def conseil_lave_linge(fenetres, puissance, maintenant):
    h = dt.datetime.fromtimestamp(maintenant).hour
    if puissance is None or puissance >= 10 or h >= 22 or h < 7:
        return None
    for f in sorted(fenetres, key=lambda x: x["debut_ts"]):
        if f["debut_ts"] <= maintenant < f["fin_ts"]:
            p = "entièrement solaire" if f["solaire_pct"] >= 95 else f"solaire à {f['solaire_pct']:.0f} %"
            perte = f" et éviterait de perdre {virgule(f['ecretage_evite_wh'] / 1000)} kWh de production" if f["ecretage_evite_wh"] >= 200 else ""
            return "Lave-linge : partez maintenant", f"Départ conseillé avant {heure(f['fin_ts'])}. Le cycle serait {p}{perte}."
        if maintenant < f["debut_ts"] < maintenant + 18 * 3600:
            demain = dt.date.fromtimestamp(f["debut_ts"]) != dt.date.fromtimestamp(maintenant)
            return f"Lave-linge : attendez {'demain ' if demain else ''}{heure(f['debut_ts'])}", f"Meilleur départ entre {heure(f['debut_ts'])} et {heure(f['fin_ts'])}."
    return None


def humidite_absolue(t, rh):
    """Grammes d'eau par m³ d'air (formule de Magnus)."""
    return 216.7 * (rh / 100 * 6.112 * math.exp(17.62 * t / (243.12 + t))) / (273.15 + t)


def conseil_aerer(pieces, dehors, maintenant):
    """`pieces` : [(nom dans une phrase, °C, %)] mesurées ; `dehors` : (°C, %). La pièce au plus grand écart."""
    if not 8 <= dt.datetime.fromtimestamp(maintenant).hour < 20 or None in dehors or dehors[0] < 2:
        return None
    ext = humidite_absolue(*dehors)
    c = [(humidite_absolue(t, rh) - ext, nom, rh) for nom, t, rh in pieces if t is not None and rh is not None and rh >= 70]
    ecart, nom, rh = max(c, default=(0, "", 0))
    if ecart < 1:
        return None
    return f"Aérer assécherait {nom}", f"{rh:.0f} % d’humidité dedans. L’air du dehors contient {virgule(ecart)} g d’eau de moins par m³ : ouvrez en grand quelques minutes."


def virgule(x, d=1):
    return f"{x:.{d}f}".replace(".", ",")


# ── Lecture de la maison ──────────────────────────────────────────────────────────────────


def delta_matter(noeud, debut, fin):
    """kWh entre deux instants, d'après le compteur cumulé (historique de home-rules, 14 jours)."""
    v = lire(8092, "/api/historique", objet=f"matter:{noeud}", cle="energy_kwh", debut=(debut - 7200) * 1000, fin=fin * 1000, limite=20000)["valeurs"]
    return hausse(sorted((x["ts"] / 1000, x["valeur"]) for x in v if x["valeur"] is not None), debut)


def hausse(v, debut):
    """Hausse d'un compteur cumulé depuis `debut`, d'après ses points (instant, valeur) triés."""
    if not v:
        return None
    avant = [x for t, x in v if t <= debut]
    total, prec = 0.0, avant[-1] if avant else v[0][1]
    for t, x in v:
        if t > debut:
            # Petite baisse : reprise après une coupure, rien à ajouter. Plus de moitié : remise à zéro.
            total += x - prec if x >= prec else x if x < prec / 2 else 0
            prec = x
    return total


def agregats(debut, fin):
    """Énergies de [debut, fin[ en kWh, SOC et températures extrêmes (§ 7)."""
    n = fin - debut
    moy = lambda e: (lambda v: None if v is None else v * n / 3600000)(promql(e, fin))
    r = {
        "pv_kwh": promql(f"max_over_time(solar_yield_kwh[{n}s])", fin),
        "maison_kwh": moy(f"avg_over_time(house_power_w[{n}s])"),
        "charge_kwh": moy(f"avg_over_time(clamp_min(venus_shunt_power_w,0)[{n}s:60s])"),
        "decharge_kwh": moy(f"-avg_over_time(clamp_max(venus_shunt_power_w,0)[{n}s:60s])"),
        "eau_kwh": promql(f'increase(tasmota_energy_total_kwh{{id="6"}}[{n}s])', fin),
        "clim_kwh": promql(f'increase(tasmota_energy_total_kwh{{id="1"}}[{n}s])', fin),
        "soc_min_pct": promql(f"min_over_time(venus_shunt_soc_percent[{n}s])", fin),
        "soc_max_pct": promql(f"max_over_time(venus_shunt_soc_percent[{n}s])", fin),
        "ext_min_c": promql(f"min_over_time(venus_temp_c[{n}s])", fin),
        "ext_max_c": promql(f"max_over_time(venus_temp_c[{n}s])", fin),
        "ensoleillement_kwh_m2": moy(f"avg_over_time(irradiance_wm2[{n}s])"),
    }
    e = [delta_matter(k, debut, fin) for k in (3, 21, 32)]
    f = [delta_matter(k, debut, fin) for k in (8, 25)]
    r["electro_kwh"], r["froid_kwh"] = (sum(x for x in l if x is not None) if any(x is not None for x in l) else None for l in (e, f))
    if r["maison_kwh"] is not None:
        r["autres_kwh"] = max(r["maison_kwh"] - sum(r[k] or 0 for k in ("eau_kwh", "clim_kwh", "electro_kwh", "froid_kwh")), 0)
    return r


def instant():
    maintenant = int(os.environ.get("HORLOGE") or dt.datetime.now().timestamp() * 1000) // 1000
    p = {v["point"]: v for v in lire(8092, "/api/v1/socle/valeurs")["valeurs"]}
    val = lambda k, defaut=None: p[k]["valeur"] if k in p and p[k]["valeur"] is not None and p[k]["qualite"] != "absente" else defaut
    plan = lire(8092, "/api/v1/plan/energie")
    prev = lire(8092, "/api/v1/plan/prevision", passe_h=1)["futur"]
    al = lire(8080, "/api/v1/alerts/etat")["resume"]
    soc, S, M, B = (float(val(k, 0)) for k in ("victron:smartshunt/soc_pct", "energie:bilan/solaire_w", "energie:bilan/maison_w", "victron:smartshunt/power_w"))
    pleine, bas, haut = pleine_et_bas(plan, soc, maintenant)
    niveau, detail, _ = disponible(soc, S, M, B, float(val("victron:mppt/bridees", 0)), plan, maintenant)
    demain = minuit(dt.date.fromtimestamp(maintenant) + dt.timedelta(days=1))
    reste = production_restante(prev["ts"], prev["pv"]["p50"], maintenant, demain)
    pv = float(val("energie:bilan/rendement_jour_kwh", 0))
    texte = phrase_energie(soc, S, M, B, pleine, bas, haut, maintenant)
    if niveau == "abondante" and 7 <= dt.datetime.fromtimestamp(maintenant).hour < 21:
        texte += " C’est le moment de lancer une machine."
    print(titre(al["critiques_a_traiter"], al["a_traiter"], 0))
    print(texte)
    print(f"Soleil {S:.0f} W · Maison {M:.0f} W · Batterie {soc:.0f} % ({B:+.0f} W) · Énergie {niveau} ({detail})")
    print("Flux", {k: round(v) for k, v in flux(S, M, B).items()})
    w = lambda k: float(val(k, 0))
    print("Usages", {k: round(v) for k, v in usages(M, w("lg:chauffe-eau/power_w"), w("toshiba:budget/power_w"), w("matter:3/power_w") + w("matter:21/power_w") + w("matter:32/power_w"), w("matter:8/power_w") + w("matter:25/power_w")).items()})
    print(f"Production du jour {virgule(pv)} kWh, {virgule(pv + reste)} prévus en fin de journée")
    print("Depuis minuit", {k: None if v is None else round(v, 2) for k, v in agregats(minuit(dt.date.fromtimestamp(maintenant)), maintenant).items()})
    print("Conseil", conseil_lave_linge(plan["lave_linge"], val("matter:3/power_w"), maintenant))
    ext = next((x for x in lire(8080, "/api/v1/venus/temperatures")["temperatures"] if x["temp_type"] == "Outdoor" and x["connected"]), {})
    pieces = [(nom, val(f"matter:{n}/temperature_c"), val(f"matter:{n}/humidity_pct")) for nom, n in (("la chambre 1", 31), ("la chambre 2", 30))]
    print("Aérer", conseil_aerer(pieces, (ext.get("temp_c"), ext.get("humidity_percent")), maintenant))
    on = [n for n in LAMPES if val(f"matter:{n}/on") is True and p[f"matter:{n}/on"]["qualite"] == "mesuree"]
    print("Lumières", "Aucune lampe allumée" if not on else f"{en_lettres(len(on), True).capitalize()} lampe{'s' if len(on) > 1 else ''} allumée{'s' if len(on) > 1 else ''}", on)
    t = {k: val(k) for k in ("matter:31/temperature_c", "matter:30/temperature_c", "matter:20/temperature_c")}
    print("Confort", {k: None if v is None else round(v, 1) for k, v in t.items()}, "unités en marche :", sum(val(f"toshiba:Shorai-{n}/power") is True for n in (31, 32, 33)))
    q = {}
    for v in p.values():
        q[v["qualite"]] = q.get(v["qualite"], 0) + 1
    print("Qualités", q)


def tests():
    f = flux(4820, 1240, 3380)
    assert f == {"soleil_maison": 1240, "soleil_batterie": 3380, "batterie_maison": 0, "pertes": 200}, f
    assert flux(0, 700, -760) == {"soleil_maison": 0, "soleil_batterie": 0, "batterie_maison": 700, "pertes": 60}
    assert flux(500, 700, -230)["batterie_maison"] == 200
    assert flux(3000, 700, 2400)["soleil_batterie"] == 2300, "jamais plus que le soleil disponible"
    assert usages(1240, 438, 510, 92, 64)["autres"] == 136 and usages(500, 0, 510, 0, 0)["autres"] == 0
    t0 = minuit(dt.date(2026, 12, 27)) + 13 * 3600
    base = {"ts": [t0 + (k + 1) * QUART for k in range(192)], "pv_w": [4000] * 8 + [0] * 184, "conso_w": [700] * 192, "ecrete_w": [0] * 192, "soc_pct": [90 + k for k in range(10)] + [99 - k * .1 for k in range(182)]}
    assert disponible(94, 4820, 1240, 3380, 0, base, t0)[0] == "suffisante"
    assert disponible(94, 4820, 1240, 3380, 0, {**base, "ecrete_w": [0] * 6 + [1200] * 6 + [0] * 180}, t0)[:2] == ("abondante", "jusqu’à 15:00 environ")
    assert disponible(60, 0, 700, -760, 1, base, t0)[0] == "abondante", "chargeurs bridés"
    assert disponible(35, 0, 700, -760, 0, base, t0)[0] == "a_economiser"
    p, b, h = pleine_et_bas(base, 90, t0 - 1)
    assert heure(p) == "15:30" and h[0] == 99
    assert phrase_energie(94, 4820, 1240, 3380, p, b, h, t0) == "La batterie se remplit : pleine vers 15:30."
    assert production_restante([t0 + 300, t0 + 1200, t0 + 90000], [3600, 4000, 9000], t0, t0 + 39600) == 1.3
    assert phrase_energie(25, 0, 700, -760, None, b, h, t0).startswith("Batterie à 25 %")
    assert phrase_energie(99, 900, 700, 20, None, b, h, t0) == "La batterie est pleine et le soleil couvre la maison."
    assert phrase_energie(80, 350, 700, -380, None, b, h, t0) == "Le soleil couvre 50 % de la maison."
    assert (titre(0, 0, 0), titre(1, 3, 0), titre(0, 2, 1), titre(0, 1, 1)) == ("Tout va bien.", "Une alarme critique.", "Deux points à regarder.", "Une source ne répond plus.")
    fen = [{"debut_ts": t0 - 3600, "fin_ts": t0 + 3600, "solaire_pct": 100, "ecretage_evite_wh": 700}]
    assert conseil_lave_linge(fen, 0.4, t0)[1] == "Départ conseillé avant 14:00. Le cycle serait entièrement solaire et éviterait de perdre 0,7 kWh de production."
    assert conseil_lave_linge(fen, 400, t0) is None and conseil_lave_linge(fen, 0.4, t0 + 10 * 3600) is None
    assert [round(humidite_absolue(*x), 1) for x in ((14.8, 70), (9.4, 59), (20, 50))] == [8.8, 5.3, 8.6]
    aere = conseil_aerer([("la chambre 1", 15.6, 78), ("la chambre 2", 14.8, 70)], (9.4, 59), t0)
    assert aere == ("Aérer assécherait la chambre 1", "78 % d’humidité dedans. L’air du dehors contient 5,0 g d’eau de moins par m³ : ouvrez en grand quelques minutes."), aere
    assert conseil_aerer([("la chambre 2", 14.8, 70)], (14.5, 95), t0) is None and conseil_aerer([("la chambre 2", 14.8, 60)], (9.4, 59), t0) is None
    assert minuit(dt.date(2026, 10, 26)) - minuit(dt.date(2026, 10, 25)) == 25 * 3600, "changement d'heure (poste réglé sur Europe/Paris)"
    print("tests : tout est conforme")


if __name__ == "__main__":
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument("--jour")
    a.add_argument("--tests", action="store_true")
    o = a.parse_args()
    if o.tests:
        tests()
    elif o.jour:
        d = dt.date.fromisoformat(o.jour)
        for k, v in agregats(minuit(d), minuit(d + dt.timedelta(days=1))).items():
            print(f"{k:24} {'—' if v is None else round(v, 2)}")
    else:
        instant()
