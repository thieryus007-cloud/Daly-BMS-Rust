#!/usr/bin/env python3
"""Passerelle BLE du Pi5 : publicités BTHome -> MQTT, sans Home Assistant.

Sources : les adaptateurs Bluetooth du Pi5 (BlueZ, via bleak) et, en option,
les relais ESPHome qui publient les trames BTHome brutes sur MQTT
(`ble/relay/<relais>/bthome`, JSON {"mac", "rssi", "data" en hexadécimal}).

Une même trame entendue par plusieurs récepteurs (même appareil, même
numéro de paquet, mêmes octets, en moins de BLE_DEDUP s) n'est publiée
qu'une fois.

Sorties, sous BLE_PREFIX (défaut santuario/ble) :
  <id>/frame   chaque nouvelle trame décodée (non conservée)
  <id>/state   dernier état connu, toutes trames confondues (conservé)
  <id>/status  online | offline (conservé ; offline après BLE_OFFLINE s sans trame)
  gateway/status  online | offline (conservé, testament MQTT)
<id> = adresse MAC en minuscules sans « : ».

Lecture seule : la passerelle n'émet rien en Bluetooth et ne se connecte à
aucun appareil.
"""
from __future__ import annotations

import asyncio
import json
import logging
import os
import signal
import sys
import threading
import time
from dataclasses import dataclass, field

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bthome  # noqa: E402

log = logging.getLogger("ble-gateway")

HEX_SEPARATORS = str.maketrans("", "", " .:-")


def normalize_mac(mac: str) -> str:
    hexa = mac.translate(HEX_SEPARATORS).upper()
    if len(hexa) != 12 or any(c not in "0123456789ABCDEF" for c in hexa):
        raise ValueError(f"adresse MAC invalide : {mac!r}")
    return ":".join(hexa[i:i + 2] for i in range(0, 12, 2))


def mac_id(mac: str) -> str:
    return mac.replace(":", "").lower()


@dataclass
class Device:
    mac: str
    name: str | None = None
    profile: str | None = None
    last_payload: bytes | None = None
    last_pid: int | None = None
    last_frame_at: float = 0.0
    last_seen: float = 0.0
    rssi: dict[str, int] = field(default_factory=dict)
    values: dict = field(default_factory=dict)
    online: bool = False
    went_offline: bool = False


class Gateway:
    """Logique pure : reçoit des publicités, renvoie les messages MQTT à publier."""

    def __init__(self, prefix: str, devices: dict[str, dict] | None = None,
                 dedup_s: float = 30, offline_s: float = 2400, publish_unknown: bool | None = None):
        self.prefix = prefix.rstrip("/")
        self.dedup_s = dedup_s
        self.offline_s = offline_s
        self._known = {normalize_mac(m): cfg for m, cfg in (devices or {}).items()}
        # Appareils non déclarés : publiés seulement sur demande, ou si aucun n'est déclaré
        # (des appareils BTHome du voisinage émettent plusieurs trames par seconde).
        self.publish_unknown = (not self._known) if publish_unknown is None else publish_unknown
        self._dev: dict[str, Device] = {}
        self._errors_logged: set[tuple[str, str]] = set()
        self._unknown_logged: set[str] = set()
        self._lock = threading.Lock()
        self.stats = {"adverts": 0, "frames": 0, "duplicates": 0, "invalid": 0, "unknown": 0}
        self.receivers: dict[str, float] = {}

    def topic(self, mac: str, leaf: str) -> str:
        return f"{self.prefix}/{mac_id(mac)}/{leaf}"

    def seen_receiver(self, receiver: str, now: float) -> None:
        """Toute publicité reçue (BTHome ou non) : sert à surveiller les récepteurs."""
        with self._lock:
            self.receivers[receiver] = now

    def on_advert(self, mac: str, data: bytes, rssi: int | None, receiver: str,
                  now: float, local_name: str | None = None) -> list[tuple[str, str, bool]]:
        mac = normalize_mac(mac)
        with self._lock:
            self.stats["adverts"] += 1
            if not self.publish_unknown and mac not in self._known:
                self.stats["unknown"] += 1
                if mac not in self._unknown_logged:
                    self._unknown_logged.add(mac)
                    log.info("appareil BTHome non déclaré %s via %s : ignoré", mac, receiver)
                return []
            try:
                frame = bthome.decode(data)
            except bthome.BTHomeError as exc:
                self.stats["invalid"] += 1
                key = (mac, str(exc))
                if key not in self._errors_logged:
                    self._errors_logged.add(key)
                    log.warning("trame BTHome ignorée de %s (%s) : %s", mac, receiver, exc)
                return []

            dev = self._dev.get(mac)
            if dev is None:
                cfg = self._known.get(mac, {})
                dev = self._dev[mac] = Device(mac=mac, name=cfg.get("name"), profile=cfg.get("profile"))
                log.info("nouvel appareil BTHome %s%s via %s", mac,
                         f" ({dev.name})" if dev.name else " (non déclaré)", receiver)
            if local_name and not dev.name:
                dev.name = local_name

            duplicate = (dev.last_payload == data and dev.last_pid == frame.packet_id
                         and now - dev.last_frame_at <= self.dedup_s)
            if rssi is not None:
                dev.rssi[receiver] = int(rssi)
            if duplicate:
                self.stats["duplicates"] += 1
                return []

            self.stats["frames"] += 1
            dev.last_payload, dev.last_pid, dev.last_frame_at = data, frame.packet_id, now
            dev.last_seen = now
            dev.rssi = {receiver: int(rssi)} if rssi is not None else {}
            values = bthome.rename(frame.values, dev.profile)
            dev.values.update(values)

            out = []
            head = {"pid": frame.packet_id, "via": receiver, "rssi": dev.rssi.get(receiver)}
            out.append((self.topic(mac, "frame"), _dump({**head, **values}), False))
            state = {"mac": mac, "name": dev.name, "last_seen": int(now), **head, **dev.values}
            out.append((self.topic(mac, "state"), _dump(state), True))
            if not dev.online:
                if dev.went_offline:
                    log.info("appareil %s%s de nouveau en ligne via %s", mac,
                             f" ({dev.name})" if dev.name else "", receiver)
                dev.online = True
                out.append((self.topic(mac, "status"), "online", True))
            return out

    def tick(self, now: float) -> list[tuple[str, str, bool]]:
        out = []
        with self._lock:
            for dev in self._dev.values():
                if dev.online and now - dev.last_seen > self.offline_s:
                    dev.online = False
                    dev.went_offline = True
                    log.warning("appareil %s%s hors ligne : aucune trame depuis %d s", dev.mac,
                                f" ({dev.name})" if dev.name else "", int(now - dev.last_seen))
                    out.append((self.topic(dev.mac, "status"), "offline", True))
        return out

    def snapshot(self) -> dict:
        with self._lock:
            online = sum(1 for d in self._dev.values() if d.online)
            return {**self.stats, "devices": len(self._dev), "online": online}

    def stats_message(self, now: float, started: float, adapters: list[str], mode: str) -> tuple[str, str, bool]:
        """Bilan conservé pour la page « Relais BLE » de daly-bms-server : compteurs depuis le
        démarrage et dernière publicité reçue par récepteur (secondes Unix)."""
        body = self.snapshot()
        with self._lock:
            body["receivers"] = {k: int(v) for k, v in sorted(self.receivers.items())}
        body.update(adapters=list(adapters), mode=mode, started=int(started), at=int(now))
        return f"{self.prefix}/gateway/stats", _dump(body), True


def parse_relay_message(topic: str, payload: bytes) -> tuple[str, bytes, int | None, str] | None:
    """`ble/relay/<relais>/bthome` -> (mac, données, rssi, récepteur) ; None si invalide."""
    parts = topic.split("/")
    if len(parts) != 4 or parts[0] != "ble" or parts[1] != "relay" or parts[3] != "bthome":
        return None
    try:
        doc = json.loads(payload)
        mac = normalize_mac(str(doc["mac"]))
        data = bytes.fromhex(str(doc["data"]).translate(HEX_SEPARATORS))
        rssi = doc.get("rssi")
        rssi = int(rssi) if isinstance(rssi, (int, float)) else None
    except (ValueError, KeyError, TypeError):
        return None
    if not data:
        return None
    return mac, data, rssi, f"relay:{parts[2]}"


def _dump(obj) -> str:
    return json.dumps(obj, separators=(",", ":"), ensure_ascii=False, sort_keys=True)


def _env_float(name: str, default: float) -> float:
    try:
        return float(os.environ.get(name, default))
    except ValueError:
        return default


def load_devices(path: str) -> dict:
    if not path or not os.path.exists(path):
        return {}
    with open(path, encoding="utf-8") as f:
        doc = json.load(f)
    return {k: v for k, v in doc.items() if not k.startswith("_")}


def passive_patterns() -> list[tuple[int, int, bytes]]:
    """Motifs du moniteur BlueZ pour BTHome v2 : (position, type AD, contenu).

    BlueZ compare un motif « service data » aux données qui SUIVENT l'UUID, sans vérifier
    l'UUID (src/shared/ad.c, match_service) : le motif porte donc sur l'octet d'information
    BTHome v2 (version 2, chiffrée ou non, déclenchée ou non), et l'UUID 0xFCD2 est vérifié
    ensuite par la passerelle.
    """
    return [(0, 0x16, bytes([info])) for info in (0x40, 0x41, 0x44, 0x45)]


async def scan_adapter(adapter: str, gw: Gateway, publish, mode: str, stop: asyncio.Event) -> None:
    from bleak import BleakScanner

    def on_detect(device, adv) -> None:
        now = time.time()
        gw.seen_receiver(adapter, now)
        data = adv.service_data.get(bthome.BTHOME_UUID128)
        if data is None:
            return
        for msg in gw.on_advert(device.address, bytes(data), adv.rssi, adapter, now, adv.local_name):
            publish(*msg)

    kwargs = {}
    if mode == "passive":
        # Écoute passive par moniteur de publicités BlueZ (mode expérimental de bluetoothd) :
        # le noyau désactive alors le filtre de doublons du contrôleur, qui sinon ne rapporte
        # qu'une publicité par adresse et par cycle de recherche (10,24 s) sur certains dongles.
        from bleak.backends.bluezdbus.advertisement_monitor import OrPattern
        kwargs["bluez"] = {"or_patterns": [OrPattern(*p) for p in passive_patterns()]}

    while not stop.is_set():
        scanner = BleakScanner(detection_callback=on_detect, adapter=adapter, scanning_mode=mode, **kwargs)
        try:
            await scanner.start()
            log.info("écoute BLE démarrée sur %s (mode %s)", adapter, mode)
            await stop.wait()
        except Exception as exc:  # adaptateur absent, BlueZ redémarré...
            log.error("écoute BLE impossible sur %s : %s ; nouvel essai dans 30 s", adapter, exc)
            try:
                await asyncio.wait_for(stop.wait(), timeout=30)
            except asyncio.TimeoutError:
                pass
        finally:
            try:
                await scanner.stop()
            except Exception:
                pass


# Écoute passive : silence de tous les adaptateurs jugé anormal. Une porte au repos émet toutes les
# 901 s ; à 1 800 s, une seule trame manquée (2 × 901 = 1 802 s) redémarrait le service pour rien.
PASSIVE_SILENCE_S = 7200


def muted_adapters(gw: Gateway, adapters: list[str], mode: str, now: float, started: float,
                   limit_s: float) -> list[str]:
    """Adaptateurs jugés muets (liste vide si tout va bien).

    Écoute active : toute publicité du voisinage compte, chaque adaptateur doit en recevoir.
    Écoute passive : seules les trames BTHome remontent, et un adaptateur peut n'entendre
    aucune porte ; seul le silence de TOUS les adaptateurs est anormal.
    """
    if limit_s <= 0 or now - started <= limit_s:
        return []
    last = {a: gw.receivers.get(a) for a in adapters}
    if mode == "passive":
        if all(t is None or now - t > limit_s for t in last.values()):
            return list(adapters)
        return []
    return [a for a, t in last.items() if t is None or now - t > limit_s]


def _make_client(client_id: str):
    import paho.mqtt.client as mqtt
    return mqtt.Client(mqtt.CallbackAPIVersion.VERSION2, client_id=client_id)


async def amain() -> int:
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(message)s", stream=sys.stdout)
    host = os.environ.get("BLE_MQTT_HOST", "127.0.0.1")
    port = int(_env_float("BLE_MQTT_PORT", 1883))
    prefix = os.environ.get("BLE_PREFIX", "santuario/ble").rstrip("/")
    if not prefix or any(c in prefix for c in "#+") or prefix.startswith(("N/", "W/", "R/", "$")):
        log.error("préfixe refusé : %r", prefix)
        return 2
    adapters = [a for a in os.environ.get("BLE_ADAPTERS", "hci0,hci1").split(",") if a.strip()]
    mode = os.environ.get("BLE_SCAN_MODE", "active")
    if mode not in ("active", "passive"):
        log.error("mode de balayage refusé : %r (active ou passive)", mode)
        return 2
    relay_topic = os.environ.get("BLE_RELAY_TOPIC", "ble/relay/+/bthome")
    # En écoute passive, seules les trames BTHome remontent : la surveillance doit attendre
    # plus longtemps qu'en écoute active, où toute publicité du voisinage compte. Une porte au repos
    # émet toutes les 15 min : sept trames manquées de suite, pas une ou deux.
    receiver_silence = _env_float("BLE_RECEIVER_SILENCE", PASSIVE_SILENCE_S if mode == "passive" else 300)
    unknown = os.environ.get("BLE_PUBLISH_UNKNOWN", "")
    gw = Gateway(prefix, load_devices(os.environ.get("BLE_DEVICES", "/etc/ble-gateway/devices.json")),
                 dedup_s=_env_float("BLE_DEDUP", 30), offline_s=_env_float("BLE_OFFLINE", 2400),
                 publish_unknown=None if unknown == "" else unknown == "1")

    loop = asyncio.get_running_loop()
    stop = asyncio.Event()
    for sig in (signal.SIGTERM, signal.SIGINT):
        loop.add_signal_handler(sig, stop.set)

    client = _make_client(os.environ.get("BLE_CLIENT_ID", "ble-gateway"))
    gateway_status = f"{prefix}/gateway/status"
    client.will_set(gateway_status, "offline", qos=1, retain=True)
    client.reconnect_delay_set(1, 30)

    def on_connect(c, _userdata, _flags, reason, _props=None):
        if reason.is_failure:
            log.error("connexion MQTT refusée : %s", reason)
            return
        c.publish(gateway_status, "online", qos=1, retain=True)
        if relay_topic:
            c.subscribe(relay_topic, qos=0)
        log.info("connecté à %s:%d%s", host, port, f", abonné à {relay_topic}" if relay_topic else "")

    def on_disconnect(_c, _userdata, _flags, reason, _props=None):
        if not stop.is_set():
            log.warning("MQTT déconnecté (%s), reconnexion automatique", reason)

    def on_message(_c, _userdata, msg):
        parsed = parse_relay_message(msg.topic, msg.payload)
        if parsed is None:
            return
        mac, data, rssi, receiver = parsed
        now = time.time()
        gw.seen_receiver(receiver, now)
        for m in gw.on_advert(mac, data, rssi, receiver, now):
            publish(*m)

    def publish(topic: str, payload: str, retain: bool) -> None:
        client.publish(topic, payload, qos=0, retain=retain)

    client.on_connect = on_connect
    client.on_disconnect = on_disconnect
    client.on_message = on_message
    client.connect_async(host, port, keepalive=30)
    client.loop_start()

    log.info("passerelle BLE : récepteurs %s (écoute %s), publication sous %s/, appareils non déclarés %s",
             ",".join(adapters), mode, prefix, "publiés" if gw.publish_unknown else "ignorés")
    tasks = [asyncio.create_task(scan_adapter(a.strip(), gw, publish, mode, stop)) for a in adapters]
    started = time.time()
    next_report = started + 60
    next_stats = started + 30
    code = 0
    try:
        while not stop.is_set():
            try:
                await asyncio.wait_for(stop.wait(), timeout=30)
            except asyncio.TimeoutError:
                pass
            now = time.time()
            for m in gw.tick(now):
                publish(*m)
            muted = muted_adapters(gw, adapters, mode, now, started, receiver_silence)
            if muted:
                log.error("récepteur muet depuis %d s : %s ; arrêt pour redémarrage par systemd",
                          int(receiver_silence), ", ".join(muted))
                code = 1
                stop.set()
            if now >= next_stats:
                publish(*gw.stats_message(now, started, adapters, mode))
                next_stats = now + 60
            if now >= next_report:
                log.info("bilan : %s", gw.snapshot())
                next_report = now + 3600
    finally:
        stop.set()
        await asyncio.gather(*tasks, return_exceptions=True)
        client.publish(gateway_status, "offline", qos=1, retain=True).wait_for_publish(2)
        client.disconnect()
        client.loop_stop()
        log.info("arrêt : %s", gw.snapshot())
    return code


if __name__ == "__main__":
    sys.exit(asyncio.run(amain()))
