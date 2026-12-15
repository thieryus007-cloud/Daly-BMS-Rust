#!/usr/bin/env python3
"""Diagnostic : décode les trames BTHome d'une capture btmon (format btsnoop, `btmon -w`).

Usage : python3 btsnoop_bthome.py capture.btsnoop [--frames]
Résumé par appareil : trames distinctes (numéro de paquet), RSSI min/max,
dernières valeurs décodées. --frames : liste chaque trame distincte.
"""
from __future__ import annotations

import argparse
import os
import struct
import sys
from datetime import datetime, timezone

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bthome  # noqa: E402

BTSNOOP_EPOCH_US = 0x00DCDDB30F2F8000  # 0001-01-01 -> 1970-01-01 en µs
MONITOR_EVENT = 3  # btmon (type 2001) : opcode 3 = événement HCI


def records(path: str):
    with open(path, "rb") as f:
        head = f.read(16)
        if head[:8] != b"btsnoop\0":
            raise SystemExit("pas un fichier btsnoop")
        datalink = struct.unpack(">I", head[12:16])[0]
        if datalink != 2001:
            raise SystemExit(f"format {datalink} non pris en charge (attendu : 2001, btmon -w)")
        while True:
            rec = f.read(24)
            if len(rec) < 24:
                return
            _orig, incl, flags, _drops, ts = struct.unpack(">IIIIq", rec)
            data = f.read(incl)
            if len(data) < incl:
                return
            yield flags & 0xFFFF, (ts - BTSNOOP_EPOCH_US) / 1e6, data


def adv_reports(event: bytes):
    """Rapports de publicité : classiques (LE Advertising Report, sous-événement 0x02) ou
    étendus (LE Extended Advertising Report, 0x0D, balayage par commandes étendues)."""
    if len(event) < 4 or event[0] != 0x3E:
        return
    if event[2] == 0x0D:
        yield from ext_adv_reports(event[3:])
        return
    if event[2] != 0x02:
        return
    p = event[3:]
    n = p[0]
    pos = 1
    types = p[pos:pos + n]; pos += n
    pos += n  # types d'adresse
    addrs = [p[pos + 6 * i: pos + 6 * i + 6] for i in range(n)]; pos += 6 * n
    lens = p[pos:pos + n]; pos += n
    datas = []
    for ln in lens:
        datas.append(p[pos:pos + ln]); pos += ln
    rssis = p[pos:pos + n]
    for i in range(min(n, len(rssis))):
        mac = ":".join(f"{b:02X}" for b in reversed(addrs[i]))
        yield mac, types[i], datas[i], struct.unpack("b", rssis[i:i + 1])[0]


def ext_adv_reports(p: bytes):
    """Rapports étendus : 24 octets fixes par rapport (type d'événement sur 2 octets, adresse,
    PHY, SID, puissance, RSSI, intervalle périodique, adresse directe), puis les données."""
    if not p:
        return
    n, pos = p[0], 1
    for _ in range(n):
        if pos + 24 > len(p):
            return
        etype = int.from_bytes(p[pos:pos + 2], "little")
        mac = ":".join(f"{b:02X}" for b in reversed(p[pos + 3:pos + 9]))
        rssi = struct.unpack("b", p[pos + 13:pos + 14])[0]
        ln = p[pos + 23]
        data = p[pos + 24:pos + 24 + ln]
        pos += 24 + ln
        yield mac, etype, data, rssi


def ad_fields(data: bytes):
    pos = 0
    while pos < len(data):
        ln = data[pos]
        if ln == 0 or pos + 1 + ln > len(data):
            return
        yield data[pos + 1], data[pos + 2: pos + 1 + ln]
        pos += 1 + ln


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("capture")
    ap.add_argument("--frames", action="store_true")
    args = ap.parse_args()

    total = 0
    dev: dict[str, dict] = {}
    for opcode, ts, data in records(args.capture):
        if opcode != MONITOR_EVENT:
            continue
        for mac, _etype, adv, rssi in adv_reports(data):
            total += 1
            name, sd = None, None
            for t, v in ad_fields(adv):
                if t == 0x09:
                    name = v.decode("utf-8", "replace")
                elif t == 0x16 and len(v) >= 2 and v[0] == 0xD2 and v[1] == 0xFC:
                    sd = v[2:]
            if sd is None:
                continue
            d = dev.setdefault(mac, {"name": None, "frames": {}, "rssi": [], "values": {}, "errors": 0,
                                     "first": ts, "last": ts})
            d["name"] = name or d["name"]
            d["rssi"].append(rssi)
            d["last"] = ts
            try:
                fr = bthome.decode(sd)
            except bthome.BTHomeError as exc:
                d["errors"] += 1
                if d["errors"] == 1:
                    print(f"{mac} trame non décodée : {exc} ({sd.hex()})")
                continue
            key = (fr.packet_id, sd)
            if key not in d["frames"]:
                d["frames"][key] = ts
                d["values"].update(fr.values)
                if args.frames:
                    when = datetime.fromtimestamp(ts, timezone.utc).strftime("%H:%M:%SZ")
                    print(f"{when} {mac} pid={fr.packet_id} rssi={rssi} {fr.values}")

    print(f"rapports de publicité : {total}, appareils BTHome : {len(dev)}")
    for mac, d in sorted(dev.items()):
        span = f"{datetime.fromtimestamp(d['first'], timezone.utc):%H:%M}-{datetime.fromtimestamp(d['last'], timezone.utc):%H:%M}Z"
        print(f"{mac} {d['name'] or ''} trames={len(d['frames'])} publicités={len(d['rssi'])} "
              f"rssi={min(d['rssi'])}..{max(d['rssi'])} {span} erreurs={d['errors']}")
        print(f"    {d['values']}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
