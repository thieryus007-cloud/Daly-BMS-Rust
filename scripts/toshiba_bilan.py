#!/usr/bin/env python3
"""Bilan des clims Toshiba Shorai sur une fenêtre glissante (par défaut 48 h).

Découpe la fenêtre en périodes à réglages constants (état relu sur chaque unité :
marche, mode, préréglage, puissance max, consigne) et donne pour chacune la
puissance de l'unité extérieure, l'énergie, la température extérieure, la
température du capteur de pièce et celles lues par les unités.

À lancer sur le Pi5 (API daly-bms-server sur localhost:8080) :

    python3 scripts/toshiba_bilan.py                 # 48 dernières heures
    python3 scripts/toshiba_bilan.py --hours 24
    python3 scripts/toshiba_bilan.py --end "2026-12-17 13:00" --hours 48

Sortie : tableau Markdown (périodes) suivi d'un bilan par tranche horaire.
Ventilation et volets ne sont pas historisés dans redb (voir Home Assistant).
"""
import argparse
import datetime as dt
import json
import subprocess
import urllib.parse
import urllib.request

UNITS = ["Shorai-31", "Shorai-32", "Shorai-33"]
PRESETS = ["standard", "Hi POWER", "silent 1", "ECO", "8 °C", "sommeil", "sol", "confort",
           "silent 2", "cheminée 1", "cheminée 2"]
MODES = ["arrêt", "auto", "froid", "chauffage", "déshum.", "ventil."]
FILL_S = 900  # valeur d'état reprise jusqu'à 15 min après le dernier point


def query(api, expr, start, end):
    url = api + "/api/v1/query_range?" + urllib.parse.urlencode(
        dict(query=expr, start=start, end=end, step=60))
    out = {}
    for r in json.load(urllib.request.urlopen(url, timeout=60))["data"]["result"]:
        out[r["metric"].get("zone", r["metric"].get("id", ""))] = {
            int(t): float(v) for t, v in r["values"]}
    return out


def filled(series, grid):
    """Valeur à chaque minute de la grille, reprise au plus FILL_S après le dernier point."""
    keys = sorted(series)
    out, i, last, last_t = {}, 0, None, None
    for t in grid:
        while i < len(keys) and keys[i] <= t:
            last, last_t = series[keys[i]], keys[i]
            i += 1
        out[t] = last if last_t is not None and t - last_t <= FILL_S else None
    return out


def unit_label(pw, mode, preset, level, target):
    if pw is None:
        return "?"
    if pw < 0.5:
        return "arrêt"
    parts = []
    if mode is not None and int(mode) != 3:
        parts.append(MODES[int(mode)] if int(mode) < len(MODES) else "mode ?")
    parts.append(PRESETS[int(preset)] if preset is not None and int(preset) < len(PRESETS) else "?")
    if level is not None:
        parts.append("%d %%" % level)
    if target is not None:
        parts.append("%g °C" % target)
    return " ".join(parts)


def stats(vals):
    v = [x for x in vals if x is not None]
    if not v:
        return None
    return sum(v) / len(v), min(v), max(v)


def fmt_range(s, digits=0):
    if s is None:
        return "—"
    f = "%." + str(digits) + "f"
    return (f + " (" + f + "–" + f + ")") % s


def journal(unit, since):
    try:
        return subprocess.run(
            ["journalctl", "-u", unit, "--since", since, "--no-pager", "-o", "short-unix"],
            capture_output=True, text=True, timeout=60).stdout.splitlines()
    except (OSError, subprocess.SubprocessError):
        return []


def journal_events(since):
    """Règles enregistrées depuis la page / l'API (journal daly-bms), commandes envoyées
    par la règle et redémarrages (journal energy-manager). Le contenu des créneaux
    n'est pas journalisé : seuls l'heure et les commandes qui en découlent le sont."""
    ev = []
    for line in journal("daly-bms", since):
        if "[Toshiba]" not in line:
            continue
        ts = int(float(line.split()[0]))
        if "règles publiées" in line:
            ev.append((ts, "règles enregistrées (page Règles)"))
        elif ": mode " in line:
            ev.append((ts, "mode " + line.split("règle ", 1)[1].strip()))
    for line in journal("energy-manager", since):
        if "toshiba_ac" not in line:
            continue
        ts = int(float(line.split()[0]))
        if "règle → commande" in line:
            unit = line.split("toshiba_ac[")[1].split("]")[0] if "toshiba_ac[" in line else "?"
            ev.append((ts, "%s ← %s" % (unit, line.split("commande", 1)[1].strip())))
        elif "toshiba_ac activé" in line:
            ev.append((ts, "redémarrage d'energy-manager (configuration relue, inchangée)"))
    return sorted(ev)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--hours", type=float, default=48)
    ap.add_argument("--end", help="fin de fenêtre 'AAAA-MM-JJ HH:MM' (heure locale), défaut maintenant")
    ap.add_argument("--api", default="http://localhost:8080")
    ap.add_argument("--min-minutes", type=int, default=5,
                    help="période plus courte fusionnée avec la précédente (transitoires)")
    ap.add_argument("--step-hours", type=float, default=1, help="largeur des tranches du bilan")
    a = ap.parse_args()

    end_dt = dt.datetime.strptime(a.end, "%Y-%m-%d %H:%M") if a.end else dt.datetime.now()
    end = int(end_dt.timestamp()) // 60 * 60
    start = end - int(a.hours * 3600)
    grid = list(range(start, end + 1, 60))

    P = filled(query(a.api, 'tasmota_power_w{id="1"}', start, end).get("1", {}), grid)
    room = query(a.api, "toshiba_room_temp_c", start, end)
    ROOM = {z: filled(s, grid) for z, s in room.items()}
    out_q = query(a.api, "toshiba_ac_outdoor_temp_c", start, end)
    OUT = {z: filled(s, grid) for z, s in out_q.items()}
    S = {}
    for name in ("power", "mode_code", "preset_code", "pwr_level_pct", "target_temp_c", "current_temp_c"):
        q = query(a.api, "toshiba_ac_" + name, start, end)
        S[name] = {u: filled(q.get(u, {}), grid) for u in UNITS}

    def outdoor(t):
        v = [OUT[z][t] for z in OUT if OUT[z][t] is not None]
        return sum(v) / len(v) if v else None

    def key(t):
        return tuple(unit_label(S["power"][u][t], S["mode_code"][u][t], S["preset_code"][u][t],
                                S["pwr_level_pct"][u][t], S["target_temp_c"][u][t]) for u in UNITS)

    # Périodes à réglages constants, transitoires courts fusionnés.
    segs = []
    for t in grid[:-1]:
        k = key(t)
        if segs and segs[-1]["key"] == k:
            segs[-1]["end"] = t + 60
        else:
            segs.append(dict(key=k, start=t, end=t + 60))
    merged = []
    for s in segs:
        if merged and (s["end"] - s["start"] < a.min_minutes * 60 or merged[-1]["key"] == s["key"]):
            merged[-1]["end"] = s["end"]
        else:
            merged.append(s)
    # Un transitoire en tête de liste : fusionné avec la suivante.
    if len(merged) > 1 and merged[0]["end"] - merged[0]["start"] < a.min_minutes * 60:
        merged[1]["start"] = merged[0]["start"]
        merged.pop(0)

    room_zones = sorted(ROOM)
    hdr = ["Période", "Durée"] + [u.replace("Shorai-", "") for u in UNITS] + [
        "Ext. °C moy (min–max)", "Puissance W moy (min–max)", "kWh"]
    hdr += ["Pièce %s °C début → fin (min–max)" % z.replace("Shorai-", "") for z in room_zones]
    hdr += ["Lu par %s °C" % u.replace("Shorai-", "") for u in UNITS]
    print("| " + " | ".join(hdr) + " |")
    print("|" + "---|" * len(hdr))
    tot_kwh = 0.0
    for s in merged:
        ts = [t for t in grid if s["start"] <= t < s["end"]]
        p = [P[t] for t in ts if P[t] is not None]
        kwh = sum(p) / 60 / 1000 if p else 0.0
        tot_kwh += kwh
        dur = (s["end"] - s["start"]) / 60
        row = ["%s → %s" % (dt.datetime.fromtimestamp(s["start"]).strftime("%d/%m %H:%M"),
                            dt.datetime.fromtimestamp(s["end"]).strftime("%d/%m %H:%M")),
               "%dh%02d" % (dur // 60, dur % 60)]
        row += list(s["key"])
        row += [fmt_range(stats([outdoor(t) for t in ts]), 1), fmt_range(stats(p)), "%.2f" % kwh]
        for z in room_zones:
            r = [ROOM[z][t] for t in ts if ROOM[z][t] is not None]
            if r:
                row.append("%.1f → %.1f (%.1f–%.1f)" % (r[0], r[-1], min(r), max(r)))
            else:
                row.append("—")
        for u in UNITS:
            row.append(fmt_range(stats([S["current_temp_c"][u][t] for t in ts]), 0))
        print("| " + " | ".join(row) + " |")
    print()
    print("Total %.2f kWh sur %.0f h." % (tot_kwh, a.hours))

    # Bilan par tranche (heure locale ronde).
    step = int(a.step_hours * 3600)
    lt = dt.datetime.fromtimestamp(start)
    t0 = start - (lt.hour * 3600 + lt.minute * 60) % step  # tranches calées sur l'heure locale
    print()
    hdr = ["Tranche", "Réglages 31 / 32 / 33", "Ext. °C", "Puissance W moy (min–max)", "kWh"]
    hdr += ["Pièce %s °C début → fin" % z.replace("Shorai-", "") for z in room_zones]
    hdr += ["Lu par %s °C" % u.replace("Shorai-", "") for u in UNITS]
    print("| " + " | ".join(hdr) + " |")
    print("|" + "---|" * len(hdr))
    while t0 < end:
        ts = [t for t in grid[:-1] if max(t0, start) <= t < t0 + step]
        t0 += step
        if not ts:
            continue
        keys = []
        for t in ts:
            k = " / ".join(key(t))
            if k not in keys:
                keys.append(k)
        p = [P[t] for t in ts if P[t] is not None]
        o = stats([outdoor(t) for t in ts])
        row = [dt.datetime.fromtimestamp(ts[0]).strftime("%d/%m %H:%M") + "–" +
               dt.datetime.fromtimestamp(ts[-1] + 60).strftime("%H:%M"),
               " puis ".join(keys), "%.1f" % o[0] if o else "—", fmt_range(stats(p)),
               "%.2f" % (sum(p) / 60 / 1000 if p else 0)]
        for z in room_zones:
            r = [ROOM[z][t] for t in ts if ROOM[z][t] is not None]
            row.append("%.1f → %.1f" % (r[0], r[-1]) if r else "—")
        for u in UNITS:
            c = stats([S["current_temp_c"][u][t] for t in ts])
            row.append("%.0f" % c[0] if c else "—")
        print("| " + " | ".join(row) + " |")

    ev = [e for e in journal_events(dt.datetime.fromtimestamp(start).strftime("%Y-%m-%d %H:%M:%S"))
          if start <= e[0] <= end]
    if ev:
        print()
        print("Événements (journaux daly-bms et energy-manager) :")
        print()
        for t, txt in ev:
            print("- %s : %s" % (dt.datetime.fromtimestamp(t).strftime("%d/%m %H:%M"), txt))


if __name__ == "__main__":
    main()
