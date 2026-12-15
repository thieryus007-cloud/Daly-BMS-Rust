"""Crée dans NeoMind les types « Daly_BMS » et « Victron_MPPT » et enregistre les appareils.

Chaque appareil est lu en lecture seule sur le topic publié par la passerelle neomind-bridge
(neomind/bms/<n>, neomind/mppt/<inst>), via le connecteur MQTT externe vers Mosquitto ; aucun
sujet de commande. Les noms de métriques suivent les champs publiés par la passerelle : NeoMind
1.5.0 enregistre tous les champs reçus et ne prend du type que les noms et unités affichés.

Identifiants administrateur NeoMind lus en JSON sur l'entrée standard ; aucun secret affiché.
Usage : python3 -I neomind_devices_setup.py --bms 1 2 3 --mppt 273 288 289 290 291 292
        (sans --bms ni --mppt : crée ou met à jour les deux types seulement)
"""
import argparse
import json
import sys
import urllib.error
import urllib.request

API = "http://127.0.0.1:9375/api"
ADAPTER_ID = "external-broker_23f12206"  # connecteur « Mosquitto Pi5 (alertes) »
PREFIX = "neomind"

F, I, S = "float", "integer", "string"
BMS_METRICS = [
    ("Soc", "État de charge", F, "%"),
    ("Soh", "État de santé", F, "%"),
    ("Dc.Voltage", "Tension pack", F, "V"),
    ("Dc.Current", "Courant (+ charge)", F, "A"),
    ("Dc.Power", "Puissance (+ charge)", F, "W"),
    ("Dc.Temperature", "Température pack", F, "°C"),
    ("Capacity", "Capacité restante", F, "Ah"),
    ("InstalledCapacity", "Capacité installée", F, "Ah"),
    ("ConsumedAmphours", "Ah consommés", F, "Ah"),
    ("TimeToGo", "Autonomie estimée", I, "s"),
    ("Balancing", "Équilibrage actif", I, ""),
    ("System.MinCellVoltage", "Tension cellule min", F, "V"),
    ("System.MaxCellVoltage", "Tension cellule max", F, "V"),
    ("System.MinVoltageCellId", "Cellule la plus basse", S, ""),
    ("System.MaxVoltageCellId", "Cellule la plus haute", S, ""),
    ("System.MinCellTemperature", "Température cellule min", F, "°C"),
    ("System.MaxCellTemperature", "Température cellule max", F, "°C"),
    ("System.MOSTemperature", "Température MOS", F, "°C"),
    ("Io.AllowToCharge", "Charge autorisée", I, ""),
    ("Io.AllowToDischarge", "Décharge autorisée", I, ""),
    ("Info.MaxChargeCurrent", "Courant de charge max (CCL)", F, "A"),
    ("Info.MaxDischargeCurrent", "Courant de décharge max (DCL)", F, "A"),
    ("History.ChargeCycles", "Cycles de charge", I, ""),
]
ALARM_LABELS = [
    ("LowVoltage", "tension basse"), ("HighVoltage", "tension haute"), ("LowSoc", "SOC bas"),
    ("HighChargeCurrent", "courant de charge élevé"),
    ("HighDischargeCurrent", "courant de décharge élevé"), ("HighCurrent", "courant élevé"),
    ("CellImbalance", "déséquilibre cellules"),
    ("HighChargeTemperature", "température de charge haute"),
    ("LowChargeTemperature", "température de charge basse"),
    ("LowCellVoltage", "tension cellule basse"), ("LowTemperature", "température basse"),
    ("HighTemperature", "température haute"), ("FuseBlown", "fusible"),
]
BMS_METRICS += [(f"Alarms.{k}", f"Alarme {label} (0/1/2)", I, "") for k, label in ALARM_LABELS]

MPPT_METRICS = [
    ("PvVoltage", "Tension PV", F, "V"),
    ("PvPower", "Puissance PV", F, "W"),
    ("BatteryVoltage", "Tension batterie", F, "V"),
    ("BatteryCurrent", "Courant de charge", F, "A"),
    ("State", "État du régulateur (code)", I, ""),
    ("Mode", "Mode (1 marche, 4 arrêt)", I, ""),
    ("MppOperationMode", "Suivi MPPT (0 arrêt, 1 limité, 2 actif)", I, ""),
    ("DeviceOffReason", "Raison d'arrêt (masque Victron)", I, ""),
    ("YieldToday", "Production du jour", F, "kWh"),
    ("MaxPowerToday", "Puissance max du jour", F, "W"),
    ("YieldTotal", "Production totale", F, "kWh"),
]


def template(type_id, name, description, categories, metrics):
    return {
        "device_type": type_id,
        "name": name,
        "description": description,
        "categories": categories,
        "mode": "full",
        "metrics": [
            {"name": n, "display_name": d, "data_type": t, "unit": u, "min": None, "max": None,
             "required": False}
            for n, d, t, u in metrics
        ],
        "uplink_samples": [],
        "commands": [],
        "default_offline_timeout_secs": 120,
        "store_raw": False,
    }


TYPES = [
    template(
        "daly_bms", "Daly_BMS",
        "BMS Daly 16S LiFePO4 (daly-bms-server), résumé toutes les 10 s par neomind-bridge sur "
        "neomind/bms/<n>. Lecture seule : aucune commande. Alarmes : 0 aucune, 1 avertissement, "
        "2 alarme.",
        ["battery", "energy"], BMS_METRICS),
    template(
        "victron_mppt", "Victron_MPPT",
        "Régulateur solaire Victron (solarcharger du Cerbo), résumé toutes les 10 s par "
        "neomind-bridge sur neomind/mppt/<instance>. Lecture seule : aucune commande. État : "
        "0 arrêt, 2 défaut, 3 bulk, 4 absorption, 5 float, 6 stockage, 7 égalisation, "
        "252 piloté par le système (DVCC).",
        ["solar", "energy"], MPPT_METRICS),
]


def req(method, path, token=None, body=None):
    headers = {"content-type": "application/json"}
    if token:
        headers["authorization"] = f"Bearer {token}"
    data = json.dumps(body).encode() if body is not None else None
    r = urllib.request.Request(API + path, data=data, method=method, headers=headers)
    try:
        with urllib.request.urlopen(r, timeout=60) as resp:
            return resp.status, json.loads(resp.read() or b"{}")
    except urllib.error.HTTPError as e:
        raw = e.read()
        try:
            return e.code, json.loads(raw)
        except ValueError:
            return e.code, {"raw": raw[:300].decode(errors="replace")}


def short(body):
    return json.dumps(body.get("data", body), ensure_ascii=False)[:200]


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--bms", nargs="*", type=int, default=[])
    parser.add_argument("--mppt", nargs="*", type=int, default=[])
    args = parser.parse_args()

    creds = json.load(sys.stdin)
    status, login = req("POST", "/auth/login", body=creds)
    if status != 200:
        sys.exit(f"connexion NeoMind refusée : HTTP {status}")
    token = (login.get("data") or login)["token"]

    for t in TYPES:
        status, body = req("POST", "/device-types", token, t)
        print(f"type {t['device_type']} ({len(t['metrics'])} métriques) : HTTP {status} {short(body)}")
        if status != 200:
            sys.exit(1)

    devices = [("daly_bms", f"daly_bms_{n}", f"Daly BMS {n}", f"{PREFIX}/bms/{n}") for n in args.bms]
    devices += [("victron_mppt", f"victron_mppt_{i}", f"Victron MPPT {i}", f"{PREFIX}/mppt/{i}")
                for i in args.mppt]
    failed = False
    for type_id, device_id, name, topic in devices:
        status, body = req("POST", "/devices", token, {
            "device_type": type_id,
            "device_id": device_id,
            "name": name,
            "adapter_type": "mqtt",
            "adapter_id": ADAPTER_ID,
            "connection_config": {"telemetry_topic": topic},
        })
        print(f"{device_id} -> {topic} : HTTP {status} {short(body)}")
        failed |= status != 200
    if failed:
        sys.exit(1)


if __name__ == "__main__":
    main()
