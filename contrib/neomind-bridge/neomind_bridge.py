"""Passerelle MQTT -> NeoMind : un JSON réduit par BMS et par MPPT, à fréquence réduite.

Pourquoi : NeoMind 1.5.0 n'accepte qu'un topic JSON par appareil et, à la réception MQTT,
enregistre tous les champs du message (la liste de métriques du type d'appareil est ignorée).
Les BMS publient ~120 champs par seconde et les MPPT une valeur par topic : ce service en fait,
toutes les BRIDGE_INTERVAL secondes, un message par appareil limité aux champs utiles.

Lit sur le Mosquitto local (aucune écriture sur ces topics) :
  santuario/bms/<n>/status                  (JSON complet de daly-bms-server, ~1 par seconde)
  N/<portail>/solarcharger/<inst>/<chemin>  (une valeur {"value": x} par topic, via le pont du Cerbo)
Publie (QoS 0, non conservé), seulement sous BRIDGE_PREFIX :
  <prefix>/bms/<n>      champs de BMS_FIELDS, imbriqués comme dans le message d'origine
  <prefix>/mppt/<inst>  champs de MPPT_PATHS
Une source muette depuis plus de BRIDGE_BMS_STALE / BRIDGE_MPPT_STALE secondes n'est plus
publiée (NeoMind passe alors l'appareil hors ligne) ; le journal le signale une fois.

Bibliothèque : paho-mqtt (paquet Debian python3-paho-mqtt, 1.x ou 2.x).
"""
from __future__ import annotations

import json
import logging
import math
import os
import signal
import threading
import time

log = logging.getLogger("neomind-bridge")

ALARMS = (
    "LowVoltage", "HighVoltage", "LowSoc", "HighChargeCurrent", "HighDischargeCurrent",
    "HighCurrent", "CellImbalance", "HighChargeTemperature", "LowChargeTemperature",
    "LowCellVoltage", "LowTemperature", "HighTemperature", "FuseBlown",
)

# Champs gardés du JSON de santuario/bms/<n>/status (chemins à points = objets imbriqués).
BMS_FIELDS = (
    "Soc", "Soh", "Dc.Voltage", "Dc.Current", "Dc.Power", "Dc.Temperature",
    "Capacity", "InstalledCapacity", "ConsumedAmphours", "TimeToGo", "Balancing",
    "System.MinCellVoltage", "System.MaxCellVoltage",
    "System.MinVoltageCellId", "System.MaxVoltageCellId",
    "System.MinCellTemperature", "System.MaxCellTemperature", "System.MOSTemperature",
    "Io.AllowToCharge", "Io.AllowToDischarge",
    "Info.MaxChargeCurrent", "Info.MaxDischargeCurrent", "History.ChargeCycles",
) + tuple(f"Alarms.{a}" for a in ALARMS)

# Chemin Venus du solarcharger -> champ publié.
MPPT_PATHS = {
    "Pv/V": "PvVoltage",
    "Yield/Power": "PvPower",
    "Dc/0/Voltage": "BatteryVoltage",
    "Dc/0/Current": "BatteryCurrent",
    "State": "State",
    "Mode": "Mode",
    "MppOperationMode": "MppOperationMode",
    "DeviceOffReason": "DeviceOffReason",
    "History/Daily/0/Yield": "YieldToday",
    "History/Daily/0/MaxPower": "MaxPowerToday",
    "Yield/User": "YieldTotal",
}


def _get(doc, dotted: str):
    cur = doc
    for part in dotted.split("."):
        if not isinstance(cur, dict) or part not in cur:
            return None
        cur = cur[part]
    return cur


def _set(out: dict, dotted: str, value) -> None:
    *parents, last = dotted.split(".")
    cur = out
    for part in parents:
        cur = cur.setdefault(part, {})
    cur[last] = value


def clean_value(value):
    """Nombre (flottant arrondi à 3 décimales), texte court, ou None si inutilisable."""
    if isinstance(value, bool):
        return int(value)
    if isinstance(value, int):
        return value
    if isinstance(value, float):
        return round(value, 3) if math.isfinite(value) else None
    if isinstance(value, str):
        return value[:64]
    return None


def reduce_bms(doc: dict) -> dict:
    out: dict = {}
    for field in BMS_FIELDS:
        value = clean_value(_get(doc, field))
        if value is not None:
            _set(out, field, value)
    return out


def _numeric_key(key: str):
    return (0, int(key)) if key.isdigit() else (1, key)


class Bridge:
    """État des sources et construction des messages ; sans I/O, pour les tests."""

    def __init__(self, portal: str, prefix: str, bms_stale: float, mppt_stale: float):
        self.portal = portal
        self.prefix = prefix.rstrip("/")
        self.bms_stale = bms_stale
        self.mppt_stale = mppt_stale
        self._lock = threading.Lock()
        self._bms: dict[str, tuple[float, dict]] = {}
        self._mppt: dict[str, dict] = {}
        self._silent: set[str] = set()
        self.stats = {"bms_in": 0, "mppt_in": 0, "invalid": 0, "published": 0}

    def subscriptions(self) -> list[str]:
        return ["santuario/bms/+/status"] + [
            f"N/{self.portal}/solarcharger/+/{path}" for path in MPPT_PATHS
        ]

    def handle(self, topic: str, payload: bytes, now: float) -> None:
        parts = topic.split("/")
        if len(parts) == 4 and parts[:2] == ["santuario", "bms"] and parts[3] == "status":
            self._handle_bms(parts[2], payload, now)
            return
        mppt_prefix = f"N/{self.portal}/solarcharger/"
        if topic.startswith(mppt_prefix):
            inst, _, path = topic[len(mppt_prefix):].partition("/")
            field = MPPT_PATHS.get(path)
            if inst.isdigit() and field is not None:
                self._handle_mppt(inst, field, payload, now)

    def _handle_bms(self, n: str, payload: bytes, now: float) -> None:
        if not n.isdigit():
            return
        try:
            doc = json.loads(payload)
        except ValueError:
            doc = None
        reduced = reduce_bms(doc) if isinstance(doc, dict) else {}
        with self._lock:
            if not reduced:
                self.stats["invalid"] += 1
                return
            self.stats["bms_in"] += 1
            self._bms[n] = (now, reduced)

    def _handle_mppt(self, inst: str, field: str, payload: bytes, now: float) -> None:
        try:
            doc = json.loads(payload) if payload else {}
        except ValueError:
            doc = None
        with self._lock:
            if not isinstance(doc, dict):
                self.stats["invalid"] += 1
                return
            self.stats["mppt_in"] += 1
            state = self._mppt.setdefault(inst, {"seen": now, "values": {}})
            state["seen"] = now
            value = clean_value(doc.get("value"))
            if value is None:  # valeur invalide ou appareil disparu côté Venus
                state["values"].pop(field, None)
            else:
                state["values"][field] = value

    def collect(self, now: float) -> list[tuple[str, str]]:
        """Messages à publier maintenant : une entrée par source encore active."""
        out = []
        with self._lock:
            for n in sorted(self._bms, key=_numeric_key):
                seen, reduced = self._bms[n]
                why = f"aucun message depuis {self.bms_stale:g} s"
                if self._fresh(f"bms/{n}", now - seen <= self.bms_stale, why):
                    out.append((f"{self.prefix}/bms/{n}", _dump(reduced)))
            for inst in sorted(self._mppt, key=_numeric_key):
                state = self._mppt[inst]
                if now - state["seen"] > self.mppt_stale:
                    active, why = False, f"aucun message depuis {self.mppt_stale:g} s"
                elif not state["values"]:
                    # Venus publie null sur tous les chemins quand l'appareil
                    # disparaît de son côté : les messages arrivent, vides.
                    active, why = False, "toutes les valeurs effacées par Venus (null)"
                else:
                    active, why = True, ""
                if self._fresh(f"mppt/{inst}", active, why):
                    out.append((f"{self.prefix}/mppt/{inst}", _dump(state["values"])))
        return out

    def stats_snapshot(self) -> dict:
        with self._lock:
            return dict(self.stats)

    def count_published(self, n: int) -> None:
        with self._lock:
            self.stats["published"] += n

    def _fresh(self, name: str, active: bool, why: str) -> bool:
        if active and name in self._silent:
            self._silent.discard(name)
            log.info("source %s revenue : publication reprise", name)
        elif not active and name not in self._silent:
            self._silent.add(name)
            log.warning("source %s suspendue (%s) : plus publiée", name, why)
        return active


def _dump(obj: dict) -> str:
    return json.dumps(obj, separators=(",", ":"), ensure_ascii=False, sort_keys=True)


def _make_client(client_id: str):
    import paho.mqtt.client as mqtt

    try:  # paho-mqtt >= 2.0
        return mqtt.Client(mqtt.CallbackAPIVersion.VERSION2, client_id=client_id)
    except (AttributeError, TypeError):  # paho-mqtt < 2.0
        return mqtt.Client(client_id=client_id)


def _env_float(name: str, default: float) -> float:
    value = float(os.environ.get(name, default))
    if value <= 0:
        raise SystemExit(f"{name} doit être positif")
    return value


def main() -> None:
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(message)s")
    host = os.environ.get("BRIDGE_MQTT_HOST", "127.0.0.1")
    port = int(os.environ.get("BRIDGE_MQTT_PORT", "1883"))
    prefix = os.environ.get("BRIDGE_PREFIX", "neomind")
    if not prefix or prefix.startswith(("santuario", "device", "N/", "W/", "R/", "$")) \
            or "#" in prefix or "+" in prefix:
        raise SystemExit(f"BRIDGE_PREFIX refusé : {prefix!r}")
    interval = _env_float("BRIDGE_INTERVAL", 10)
    bridge = Bridge(
        portal=os.environ.get("BRIDGE_PORTAL", "d81d13b31a8b"),
        prefix=prefix,
        bms_stale=_env_float("BRIDGE_BMS_STALE", 30),
        mppt_stale=_env_float("BRIDGE_MPPT_STALE", 120),
    )
    client = _make_client(os.environ.get("BRIDGE_CLIENT_ID", "neomind-bridge"))
    client.reconnect_delay_set(min_delay=1, max_delay=30)

    def on_connect(cl, userdata, flags, reason_code, properties=None):
        failed = getattr(reason_code, "is_failure", None)
        if failed is None:
            failed = reason_code != 0
        if failed:
            log.warning("connexion MQTT refusée : %s", reason_code)
            return
        topics = bridge.subscriptions()
        cl.subscribe([(t, 0) for t in topics])
        log.info("connecté à %s:%d, %d abonnements", host, port, len(topics))

    stop = threading.Event()

    def on_disconnect(cl, userdata, *args):
        if not stop.is_set():
            reason = args[-2] if len(args) >= 2 else args[0] if args else "?"
            log.warning("déconnecté du broker MQTT (%s), reconnexion automatique", reason)

    def on_message(cl, userdata, msg):
        bridge.handle(msg.topic, msg.payload, time.monotonic())

    client.on_connect = on_connect
    client.on_disconnect = on_disconnect
    client.on_message = on_message

    signal.signal(signal.SIGTERM, lambda *_: stop.set())
    signal.signal(signal.SIGINT, lambda *_: stop.set())

    log.info("passerelle NeoMind : publication sous %s/ toutes les %g s", bridge.prefix, interval)
    client.connect_async(host, port, keepalive=30)
    client.loop_start()

    start = next_tick = time.monotonic()
    next_report = start + 60  # premier bilan après 1 min, puis toutes les heures
    while not stop.wait(max(0.0, next_tick - time.monotonic())):
        now = time.monotonic()
        next_tick = max(next_tick + interval, now + interval / 2)
        if client.is_connected():
            sent = sum(
                client.publish(topic, payload, qos=0, retain=False).rc == 0
                for topic, payload in bridge.collect(now)
            )
            bridge.count_published(sent)
        if now >= next_report:
            s = bridge.stats_snapshot()
            log.info("bilan depuis le démarrage : reçus BMS %d, MPPT %d, invalides %d ; publiés %d",
                     s["bms_in"], s["mppt_in"], s["invalid"], s["published"])
            next_report = now + 3600

    log.info("arrêt demandé")
    client.loop_stop()
    client.disconnect()


if __name__ == "__main__":
    main()
