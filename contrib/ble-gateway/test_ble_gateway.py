"""Tests de la passerelle BLE (python3 -m unittest -v test_ble_gateway)."""
import json
import logging
import os
import pathlib
import struct
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bthome  # noqa: E402
import ble_gateway as bg  # noqa: E402

MAC = "C0:FF:EE:00:00:01"


def frame_a(pid, activity=1, motion=1, button=0, pitch=-123, roll=45, yaw=3600):
    """Trame A du firmware xiao_door_sensor : événement + orientation (dixièmes de degré)."""
    return bytes([0x44, 0x00, pid, 0x0F, activity, 0x21, motion, 0x2B, 0, 0x2C, 0, 0x3A, button]) \
        + b"".join(b"\x3f" + struct.pack("<h", v) for v in (pitch, roll, yaw))


def frame_b(pid, battery=100, temp_cc=2137, mv=4012, low=0):
    """Trame B : santé périodique."""
    return bytes([0x44, 0x00, pid, 0x01, battery, 0x02]) + struct.pack("<h", temp_cc) \
        + b"\x0c" + struct.pack("<H", mv) + bytes([0x15, low])


def frame_c(pid, acc=9810, gyro=1500, x=-123456, y=0, z=9806650):
    """Trame C : IMU brute (magnitudes + accélération signée par axe)."""
    return bytes([0x44, 0x00, pid, 0x51]) + struct.pack("<H", acc) + b"\x52" + struct.pack("<H", gyro) \
        + b"".join(b"\x63" + struct.pack("<i", v) for v in (x, y, z))


class Decode(unittest.TestCase):
    def test_trame_a(self):
        f = bthome.decode(frame_a(7))
        self.assertTrue(f.trigger_based)
        self.assertEqual(f.packet_id, 7)
        self.assertEqual(f.values, {"generic": 1, "motion": 1, "tamper": 0, "vibration": 0, "button": 0,
                                    "rotation_1": -12.3, "rotation_2": 4.5, "rotation_3": 360.0})

    def test_trame_b(self):
        f = bthome.decode(frame_b(8))
        self.assertEqual(f.values, {"battery": 100, "temperature": 21.37, "voltage": 4.012, "battery_low": 0})

    def test_trame_c(self):
        f = bthome.decode(frame_c(9))
        self.assertEqual(f.values, {"acceleration_1": 9.81, "gyroscope": 1.5, "acceleration_2": -0.123456,
                                    "acceleration_3": 0.0, "acceleration_4": 9.80665})

    def test_profil_xiao(self):
        v = bthome.rename(bthome.decode(frame_a(1)).values, "xiao_door")
        self.assertEqual((v["activity"], v["pitch"], v["roll"], v["yaw"]), (1, -12.3, 4.5, 360.0))
        v = bthome.rename(bthome.decode(frame_c(1)).values, "xiao_door")
        self.assertEqual(sorted(v), ["accel_magnitude", "accel_x", "accel_y", "accel_z", "gyroscope"])

    def test_texte_et_brut(self):
        f = bthome.decode(bytes([0x40, 0x53, 3]) + b"abc" + bytes([0x54, 2, 0xDE, 0xAD]))
        self.assertEqual(f.values, {"text": "abc", "raw": "dead"})
        self.assertFalse(f.trigger_based)

    def test_infos_appareil_non_publiees(self):
        f = bthome.decode(bytes([0x40, 0xF0, 1, 0, 0x01, 55]))
        self.assertEqual(f.values, {"battery": 55})

    def test_refus(self):
        for data, motif in ((b"", "vide"), (bytes([0x45, 0x01, 50]), "chiffrée"),
                            (bytes([0x20, 0x01, 50]), "version"), (bytes([0x44, 0x99, 1]), "inconnu"),
                            (bytes([0x44, 0x02, 0x10]), "tronqué"), (bytes([0x44, 0x53]), "tronqué")):
            with self.assertRaisesRegex(bthome.BTHomeError, motif):
                bthome.decode(data)


class GatewayTests(unittest.TestCase):
    def setUp(self):
        self.gw = bg.Gateway("santuario/ble/", {MAC.lower(): {"name": "Porte 01", "profile": "xiao_door"}},
                             dedup_s=30, offline_s=2400)
        self.base = "santuario/ble/c0ffee000001/"

    def test_premiere_trame(self):
        out = self.gw.on_advert(MAC, frame_a(1), -60, "hci1", now=1000.0)
        self.assertEqual([(t, r) for t, _, r in out],
                         [(self.base + "frame", False), (self.base + "state", True), (self.base + "status", True)])
        frame = json.loads(out[0][1])
        self.assertEqual((frame["pid"], frame["via"], frame["rssi"], frame["pitch"]), (1, "hci1", -60, -12.3))
        state = json.loads(out[1][1])
        self.assertEqual((state["name"], state["mac"], state["last_seen"]), ("Porte 01", MAC, 1000))
        self.assertEqual(out[2][1], "online")

    def test_doublon_entre_recepteurs(self):
        self.gw.on_advert(MAC, frame_a(1), -60, "hci1", now=1000.0)
        self.assertEqual(self.gw.on_advert(MAC, frame_a(1), -75, "hci0", now=1000.4), [])
        self.assertEqual(self.gw.on_advert(MAC, frame_a(1), -70, "relay:xiao-ble-proxy-1", now=1001.0), [])
        self.assertEqual(self.gw.snapshot()["duplicates"], 2)
        out = self.gw.on_advert(MAC, frame_a(2), -61, "hci0", now=1005.0)
        self.assertEqual(len(out), 2)  # nouvelle trame : frame + state, déjà en ligne

    def test_meme_numero_hors_fenetre_republie(self):
        self.gw.on_advert(MAC, frame_b(5), -60, "hci1", now=0.0)
        self.assertEqual(len(self.gw.on_advert(MAC, frame_b(5), -60, "hci1", now=31.0)), 2)

    def test_etat_cumule_les_trames(self):
        self.gw.on_advert(MAC, frame_a(1), -60, "hci1", now=0.0)
        self.gw.on_advert(MAC, frame_b(2), -60, "hci1", now=1.0)
        out = self.gw.on_advert(MAC, frame_c(3), -60, "hci1", now=2.0)
        state = json.loads(out[1][1])
        for key in ("pitch", "temperature", "voltage", "accel_x", "activity"):
            self.assertIn(key, state)
        frame = json.loads(out[0][1])
        self.assertNotIn("pitch", frame)  # la trame ne contient que ses propres valeurs

    def test_appareil_non_declare_ignore(self):
        with self.assertLogs("ble-gateway", logging.INFO):
            self.assertEqual(self.gw.on_advert("aa:bb:cc:dd:ee:ff", frame_a(1), -80, "hci0", now=0.0), [])
        with self.assertNoLogs("ble-gateway", logging.INFO):  # journalisé une seule fois
            self.assertEqual(self.gw.on_advert("aa:bb:cc:dd:ee:ff", frame_a(2), -80, "hci0", now=1.0), [])
        self.assertEqual(self.gw.snapshot()["unknown"], 2)

    def test_appareil_non_declare_publie_sur_demande(self):
        gw = bg.Gateway("santuario/ble", {MAC: {"name": "Porte 01"}}, publish_unknown=True)
        out = gw.on_advert("aa:bb:cc:dd:ee:ff", frame_a(1), -80, "hci0", now=0.0, local_name="XIAO-DOOR")
        state = json.loads(out[1][1])
        self.assertEqual(state["name"], "XIAO-DOOR")
        self.assertIn("rotation_1", state)  # sans profil : noms génériques

    def test_sans_liste_tout_est_publie(self):
        gw = bg.Gateway("santuario/ble")
        self.assertTrue(gw.publish_unknown)
        self.assertEqual(len(gw.on_advert(MAC, frame_b(1), -60, "hci1", now=0.0)), 3)

    def test_hors_ligne_puis_retour(self):
        self.gw.on_advert(MAC, frame_b(1), -60, "hci1", now=0.0)
        self.assertEqual(self.gw.tick(now=2400.0), [])
        with self.assertLogs("ble-gateway", logging.WARNING):
            self.assertEqual(self.gw.tick(now=2401.0), [(self.base + "status", "offline", True)])
        self.assertEqual(self.gw.tick(now=3000.0), [])  # signalé une seule fois
        with self.assertLogs("ble-gateway", logging.INFO) as logs:
            out = self.gw.on_advert(MAC, frame_b(2), -60, "hci1", now=3001.0)
        self.assertEqual(out[-1], (self.base + "status", "online", True))
        self.assertTrue(any("de nouveau en ligne" in line for line in logs.output))

    def test_trame_invalide_journalisee_une_fois(self):
        with self.assertLogs("ble-gateway", logging.WARNING):
            self.assertEqual(self.gw.on_advert(MAC, bytes([0x45, 1, 2]), -60, "hci1", now=0.0), [])
        with self.assertNoLogs("ble-gateway", logging.WARNING):
            self.gw.on_advert(MAC, bytes([0x45, 1, 2]), -60, "hci0", now=1.0)
        self.assertEqual(self.gw.snapshot()["invalid"], 2)

    def test_recepteur_muet_ecoute_active(self):
        self.gw.seen_receiver("hci0", 0.0)
        self.gw.seen_receiver("hci1", 250.0)
        self.assertEqual(bg.muted_adapters(self.gw, ["hci0", "hci1"], "active", 301.0, 0.0, 300), ["hci0"])
        self.assertEqual(bg.muted_adapters(self.gw, ["hci0", "hci1", "hci2"], "active", 301.0, 0.0, 300),
                         ["hci0", "hci2"])  # hci2 n'a jamais rien reçu
        self.assertEqual(bg.muted_adapters(self.gw, ["hci0"], "active", 299.0, 0.0, 300), [])  # démarrage

    def test_recepteur_muet_ecoute_passive(self):
        # hci0 n'entend aucune porte : normal tant qu'un autre adaptateur reçoit
        self.gw.seen_receiver("hci1", 1000.0)
        self.assertEqual(bg.muted_adapters(self.gw, ["hci0", "hci1"], "passive", 2000.0, 0.0, 1800), [])
        self.assertEqual(bg.muted_adapters(self.gw, ["hci0", "hci1"], "passive", 2801.0, 0.0, 1800),
                         ["hci0", "hci1"])
        self.assertEqual(bg.muted_adapters(self.gw, ["hci0", "hci1"], "passive", 2801.0, 0.0, 0), [])  # désactivée

    def test_trames_manquees_sans_redemarrage(self):
        # Une seule porte alimentée, une trame toutes les 901 s : six manquées de suite restent normales.
        self.gw.seen_receiver("hci1", 0.0)
        muets = lambda t: bg.muted_adapters(self.gw, ["hci0", "hci1"], "passive", t, 0.0, bg.PASSIVE_SILENCE_S)
        self.assertEqual(muets(2 * 901), [])
        self.assertEqual(muets(7 * 901), [])
        self.assertEqual(muets(9 * 901), ["hci0", "hci1"])

    def test_unite_systemd_au_meme_seuil(self):
        unite = (pathlib.Path(__file__).parent / "ble-gateway.service").read_text(encoding="utf-8")
        self.assertIn(f"BLE_RECEIVER_SILENCE={bg.PASSIVE_SILENCE_S}\n", unite)


    def test_bilan_publie(self):
        self.gw.on_advert(MAC, frame_a(1), -60, "relay:xiao-ble-proxy-1", now=1000.0)
        self.gw.seen_receiver("relay:xiao-ble-proxy-1", 1000.4)
        self.gw.seen_receiver("hci1", 990.0)
        topic, payload, retain = self.gw.stats_message(1010.7, 500.0, ["hci0", "hci1"], "passive")
        self.assertEqual((topic, retain), ("santuario/ble/gateway/stats", True))
        body = json.loads(payload)
        self.assertEqual((body["frames"], body["devices"], body["online"]), (1, 1, 1))
        self.assertEqual(body["receivers"], {"hci1": 990, "relay:xiao-ble-proxy-1": 1000})
        self.assertEqual((body["adapters"], body["mode"], body["started"], body["at"]),
                         (["hci0", "hci1"], "passive", 500, 1010))


class Relay(unittest.TestCase):
    def test_message_valide(self):
        payload = json.dumps({"mac": "c0:ff:ee:00:00:01", "rssi": -71, "data": frame_b(4).hex(".")}).encode()
        self.assertEqual(bg.parse_relay_message("ble/relay/xiao-ble-proxy-2/bthome", payload),
                         (MAC, frame_b(4), -71, "relay:xiao-ble-proxy-2"))

    def test_messages_refuses(self):
        good = json.dumps({"mac": MAC, "data": "4400"}).encode()
        self.assertIsNone(bg.parse_relay_message("ble/relay/x/autre", good))
        self.assertIsNone(bg.parse_relay_message("ble/relay/bthome", good))
        for bad in (b"pas du json", b'{"mac": "zz", "data": "44"}', b'{"mac": "' + MAC.encode() + b'"}',
                    b'{"mac": "' + MAC.encode() + b'", "data": "4g"}', b'{"mac": "' + MAC.encode() + b'", "data": ""}'):
            self.assertIsNone(bg.parse_relay_message("ble/relay/x/bthome", bad), bad)

    def test_rssi_absent(self):
        payload = json.dumps({"mac": MAC, "data": "4400"}).encode()
        self.assertEqual(bg.parse_relay_message("ble/relay/p/bthome", payload)[2], None)


class PassivePatterns(unittest.TestCase):
    """Les motifs suivent la règle de BlueZ : données de service comparées sans l'UUID."""

    @staticmethod
    def bluez_match(service_payload: bytes) -> bool:
        return any(t == 0x16 and service_payload[off:off + len(c)] == c
                   for off, t, c in bg.passive_patterns())

    def test_trames_du_firmware_reconnues(self):
        for frame in (frame_a(1), frame_b(2), frame_c(3), bytes([0x40, 0x01, 50])):
            self.assertTrue(self.bluez_match(frame), frame.hex())

    def test_autres_donnees_refusees(self):
        self.assertFalse(self.bluez_match(bytes([0xD2, 0xFC, 0x44])))  # UUID compris : faux
        self.assertFalse(self.bluez_match(bytes([0x20, 0x01, 50])))  # BTHome v1


class Mac(unittest.TestCase):
    def test_normalisation(self):
        self.assertEqual(bg.normalize_mac("c0ffee000001"), MAC)
        self.assertEqual(bg.mac_id(MAC), "c0ffee000001")
        with self.assertRaises(ValueError):
            bg.normalize_mac("D2:3A:F7")


if __name__ == "__main__":
    unittest.main()
