"""Décodage BTHome v2 (données de service UUID 0xFCD2), sans dépendance.

Table des objets reprise de la bibliothèque de référence bthome-ble 3.27.1
(const.py, MEAS_TYPES) : identifiant -> (nom, longueur, signé, facteur).
Un nom présent plusieurs fois dans une trame est numéroté _1, _2, ... dans
l'ordre de la trame (même convention que bthome-ble, donc mêmes noms que
dans Home Assistant : rotation_1..3, acceleration_1..4).
"""
from __future__ import annotations

from collections import Counter
from dataclasses import dataclass, field

BTHOME_UUID16 = 0xFCD2
BTHOME_UUID128 = "0000fcd2-0000-1000-8000-00805f9b34fb"

# Formats particuliers
BIN = "binary"        # 1 octet, 0/1
EVENT = "event"       # bouton / variateur : valeur brute
LENPFX = "lenpfx"     # texte, brut, commande : 1 octet de longueur puis les données
INFO = "info"         # informations d'appareil (type, version) : non publiées

# id: (nom, longueur, signé, facteur, format)
OBJECTS: dict[int, tuple[str, int, bool, float, str]] = {
    0x00: ("packet_id", 1, False, 1, ""),
    0x01: ("battery", 1, False, 1, ""),
    0x02: ("temperature", 2, True, 0.01, ""),
    0x03: ("humidity", 2, False, 0.01, ""),
    0x04: ("pressure", 3, False, 0.01, ""),
    0x05: ("illuminance", 3, False, 0.01, ""),
    0x06: ("mass_kg", 2, False, 0.01, ""),
    0x07: ("mass_lb", 2, False, 0.01, ""),
    0x08: ("dew_point", 2, True, 0.01, ""),
    0x09: ("count", 1, False, 1, ""),
    0x0A: ("energy", 3, False, 0.001, ""),
    0x0B: ("power", 3, False, 0.01, ""),
    0x0C: ("voltage", 2, False, 0.001, ""),
    0x0D: ("pm25", 2, False, 1, ""),
    0x0E: ("pm10", 2, False, 1, ""),
    0x0F: ("generic", 1, False, 1, BIN),
    0x10: ("power_on", 1, False, 1, BIN),
    0x11: ("opening", 1, False, 1, BIN),
    0x12: ("co2", 2, False, 1, ""),
    0x13: ("voc", 2, False, 1, ""),
    0x14: ("moisture", 2, False, 0.01, ""),
    0x15: ("battery_low", 1, False, 1, BIN),
    0x16: ("battery_charging", 1, False, 1, BIN),
    0x17: ("carbon_monoxide", 1, False, 1, BIN),
    0x18: ("cold", 1, False, 1, BIN),
    0x19: ("connectivity", 1, False, 1, BIN),
    0x1A: ("door", 1, False, 1, BIN),
    0x1B: ("garage_door", 1, False, 1, BIN),
    0x1C: ("gas_detected", 1, False, 1, BIN),
    0x1D: ("heat", 1, False, 1, BIN),
    0x1E: ("light", 1, False, 1, BIN),
    0x1F: ("lock", 1, False, 1, BIN),
    0x20: ("moisture_detected", 1, False, 1, BIN),
    0x21: ("motion", 1, False, 1, BIN),
    0x22: ("moving", 1, False, 1, BIN),
    0x23: ("occupancy", 1, False, 1, BIN),
    0x24: ("plug", 1, False, 1, BIN),
    0x25: ("presence", 1, False, 1, BIN),
    0x26: ("problem", 1, False, 1, BIN),
    0x27: ("running", 1, False, 1, BIN),
    0x28: ("safety", 1, False, 1, BIN),
    0x29: ("smoke", 1, False, 1, BIN),
    0x2A: ("sound", 1, False, 1, BIN),
    0x2B: ("tamper", 1, False, 1, BIN),
    0x2C: ("vibration", 1, False, 1, BIN),
    0x2D: ("window", 1, False, 1, BIN),
    0x2E: ("humidity", 1, False, 1, ""),
    0x2F: ("moisture", 1, False, 1, ""),
    0x3A: ("button", 1, False, 1, EVENT),
    0x3B: ("command", 0, False, 1, LENPFX),
    0x3C: ("dimmer", 2, False, 1, EVENT),
    0x3D: ("count", 2, False, 1, ""),
    0x3E: ("count", 4, False, 1, ""),
    0x3F: ("rotation", 2, True, 0.1, ""),
    0x40: ("distance_mm", 2, False, 1, ""),
    0x41: ("distance_m", 2, False, 0.1, ""),
    0x42: ("duration", 3, False, 0.001, ""),
    0x43: ("current", 2, False, 0.001, ""),
    0x44: ("speed", 2, False, 0.01, ""),
    0x45: ("temperature", 2, True, 0.1, ""),
    0x46: ("uv_index", 1, False, 0.1, ""),
    0x47: ("volume", 2, False, 0.1, ""),
    0x48: ("volume_ml", 2, False, 1, ""),
    0x49: ("volume_flow_rate", 2, False, 0.001, ""),
    0x4A: ("voltage", 2, False, 0.1, ""),
    0x4B: ("gas", 3, False, 0.001, ""),
    0x4C: ("gas", 4, False, 0.001, ""),
    0x4D: ("energy", 4, False, 0.001, ""),
    0x4E: ("volume", 4, False, 0.001, ""),
    0x4F: ("water", 4, False, 0.001, ""),
    0x50: ("timestamp", 4, False, 1, ""),
    0x51: ("acceleration", 2, False, 0.001, ""),
    0x52: ("gyroscope", 2, False, 0.001, ""),
    0x53: ("text", 0, False, 1, LENPFX),
    0x54: ("raw", 0, False, 1, LENPFX),
    0x55: ("volume_storage", 4, False, 0.001, ""),
    0x56: ("conductivity", 2, False, 1, ""),
    0x57: ("temperature", 1, True, 1, ""),
    0x58: ("temperature", 1, True, 0.35, ""),
    0x59: ("count", 1, True, 1, ""),
    0x5A: ("count", 2, True, 1, ""),
    0x5B: ("count", 4, True, 1, ""),
    0x5C: ("power", 4, True, 0.01, ""),
    0x5D: ("current", 2, True, 0.001, ""),
    0x5E: ("direction", 2, False, 0.01, ""),
    0x5F: ("precipitation", 2, False, 0.1, ""),
    0x60: ("channel", 1, False, 1, ""),
    0x61: ("rotational_speed", 2, False, 1, ""),
    0x62: ("speed", 4, True, 0.000001, ""),
    0x63: ("acceleration", 4, True, 0.000001, ""),
    0x64: ("light_level", 1, False, 1, ""),
    0x65: ("settings_revision", 1, False, 1, ""),
    0x66: ("frequency", 2, False, 0.01, ""),
    0x67: ("progress", 1, False, 1, ""),
    0xF0: ("device_type_id", 2, False, 1, INFO),
    0xF1: ("firmware_version", 4, False, 1, INFO),
    0xF2: ("firmware_version", 3, False, 1, INFO),
}


class BTHomeError(ValueError):
    """Trame non décodable (version, chiffrement, objet inconnu, trame tronquée)."""


@dataclass
class Frame:
    trigger_based: bool
    packet_id: int | None
    values: dict[str, float | int | str] = field(default_factory=dict)


def _decimals(factor: float) -> int:
    text = f"{factor:.6f}".rstrip("0")
    return len(text.split(".")[1]) if "." in text else 0


def decode(data: bytes) -> Frame:
    """Décode les données de service BTHome (octets qui suivent l'UUID 0xFCD2)."""
    if not data:
        raise BTHomeError("trame vide")
    info = data[0]
    if info & 0x01:
        raise BTHomeError("trame chiffrée : non prise en charge")
    version = (info >> 5) & 0x07
    if version != 2:
        raise BTHomeError(f"version BTHome {version} : seule la v2 est prise en charge")

    items: list[tuple[str, float | int | str]] = []
    packet_id = None
    pos = 1
    while pos < len(data):
        obj_id = data[pos]
        spec = OBJECTS.get(obj_id)
        if spec is None:
            raise BTHomeError(f"objet 0x{obj_id:02X} inconnu à la position {pos}")
        name, length, signed, factor, fmt = spec
        pos += 1
        if fmt == LENPFX:
            if pos >= len(data):
                raise BTHomeError(f"objet 0x{obj_id:02X} tronqué")
            length = data[pos]
            pos += 1
        raw = data[pos:pos + length]
        if len(raw) != length:
            raise BTHomeError(f"objet 0x{obj_id:02X} tronqué")
        pos += length
        if fmt == INFO:
            continue
        if fmt == LENPFX:
            value: float | int | str = raw.decode("utf-8", "replace") if name == "text" else raw.hex()
        else:
            number = int.from_bytes(raw, "little", signed=signed)
            if obj_id == 0x00:
                packet_id = number
                continue
            value = number if factor == 1 else round(number * factor, _decimals(factor))
        items.append((name, value))

    counts = Counter(name for name, _ in items)
    seen: Counter[str] = Counter()
    values: dict[str, float | int | str] = {}
    for name, value in items:
        if counts[name] > 1:
            seen[name] += 1
            name = f"{name}_{seen[name]}"
        values[name] = value
    return Frame(trigger_based=bool(info & 0x04), packet_id=packet_id, values=values)


# Noms parlants pour les portes XIAO (firmware xiao_door_sensor : trames A, B, C).
XIAO_DOOR_NAMES = {
    "generic": "activity",
    "rotation_1": "pitch",
    "rotation_2": "roll",
    "rotation_3": "yaw",
    "acceleration_1": "accel_magnitude",
    "acceleration_2": "accel_x",
    "acceleration_3": "accel_y",
    "acceleration_4": "accel_z",
}

PROFILES = {"xiao_door": XIAO_DOOR_NAMES}


def rename(values: dict, profile: str | None) -> dict:
    names = PROFILES.get(profile or "", {})
    return {names.get(k, k): v for k, v in values.items()}
