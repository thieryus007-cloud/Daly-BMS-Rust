"""Tests de neomind_bridge (sans broker) : python3 -m unittest -v test_neomind_bridge"""
import importlib.util
import json
import logging
import pathlib
import unittest

HERE = pathlib.Path(__file__).resolve().parent


def load(name):
    spec = importlib.util.spec_from_file_location(name, HERE / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


nb = load("neomind_bridge")
setup = load("neomind_devices_setup")

PORTAL = "d81d13b31a8b"

# Forme réelle de santuario/bms/<n>/status (15/12/2026), raccourcie pour les listes longues.
BMS_STATUS = {
    "address": 2, "Name": "BMS-320Ah", "timestamp": "2026-12-15T12:46:31.188671394Z",
    "Dc": {"Power": 441.15997, "Voltage": 53.8, "Current": 8.2, "Temperature": 13.0},
    "InstalledCapacity": 320.0, "ConsumedAmphours": 0.64001465, "Capacity": 319.36,
    "BmsCapacity": 319.3, "Soc": 99.8, "Soh": 100.0, "TimeToGo": 0, "Balancing": 0,
    "SystemSwitch": 1,
    "Alarms": {a: 0 for a in nb.ALARMS} | {"LowChargeTemperature": 1},
    "AlarmDetails": [{"Label": "Température de charge basse", "Level": 1, "IsState": False}],
    "Info": {"ChargeRequest": 0, "MaxChargeVoltage": 0.0, "MaxChargeCurrent": 180.0,
             "MaxDischargeCurrent": 100.0, "MaxChargeCellVoltage": 0.0, "HeatingCurrent": 0.0},
    "History": {"ChargeCycles": 53, "MinimumVoltage": 0.0, "MaximumVoltage": 0.0,
                "TotalAhDrawn": 0.0},
    "System": {"MinVoltageCellId": "C16", "MinCellVoltage": 3.364, "MaxVoltageCellId": "C12",
               "MaxCellVoltage": 3.379, "MinTemperatureCellId": "C1", "MinCellTemperature": 11.0,
               "MaxTemperatureCellId": "C2", "MaxCellTemperature": 13.0, "MOSTemperature": 13.0,
               "NrOfModulesOnline": 1, "NrOfCellsPerBattery": 16},
    "Voltages": {f"Cell{i}": 3.37 for i in range(1, 17)},
    "Balances": {f"Cell{i}": 0 for i in range(1, 17)},
    "Io": {"AllowToCharge": 1, "AllowToDischarge": 1, "AllowToBalance": 1, "AllowToHeat": 0,
           "ExternalRelay": 0},
    "Heating": 0, "FirmwareSW": "", "FirmwareHW": "",
    "TimeToSoC": {str(p): 1000 * p for p in range(0, 101, 5)},
}


def flatten(obj, parent=""):
    out = {}
    for key, value in obj.items():
        path = f"{parent}{key}"
        if isinstance(value, dict):
            out.update(flatten(value, path + "."))
        else:
            out[path] = value
    return out


def venus(value):
    return json.dumps({"value": value}).encode()


class ReduceBms(unittest.TestCase):
    def test_garde_exactement_les_champs_prevus(self):
        flat = flatten(nb.reduce_bms(BMS_STATUS))
        self.assertEqual(set(flat), set(nb.BMS_FIELDS))
        self.assertEqual(len(flat), 36)

    def test_valeurs_et_arrondi(self):
        reduced = nb.reduce_bms(BMS_STATUS)
        self.assertEqual(reduced["Dc"]["Power"], 441.16)
        self.assertEqual(reduced["ConsumedAmphours"], 0.64)
        self.assertEqual(reduced["System"]["MinVoltageCellId"], "C16")
        self.assertEqual(reduced["Alarms"]["LowChargeTemperature"], 1)

    def test_champs_absents_ou_invalides_omis(self):
        doc = {"Soc": float("nan"), "Soh": None, "Dc": {"Voltage": True}, "Capacity": [1]}
        self.assertEqual(nb.reduce_bms(doc), {"Dc": {"Voltage": 1}})


class BridgeTests(unittest.TestCase):
    def setUp(self):
        self.b = nb.Bridge(PORTAL, "neomind/", bms_stale=30, mppt_stale=120)

    def test_abonnements_explicites(self):
        subs = self.b.subscriptions()
        self.assertIn("santuario/bms/+/status", subs)
        self.assertIn(f"N/{PORTAL}/solarcharger/+/Pv/V", subs)
        self.assertEqual(len(subs), 1 + len(nb.MPPT_PATHS))
        self.assertFalse(any("#" in s for s in subs))

    def test_bms_publie_sous_le_prefixe(self):
        self.b.handle("santuario/bms/2/status", json.dumps(BMS_STATUS).encode(), now=100.0)
        out = self.b.collect(now=105.0)
        self.assertEqual([t for t, _ in out], ["neomind/bms/2"])
        self.assertEqual(json.loads(out[0][1]), nb.reduce_bms(BMS_STATUS))

    def test_bms_muet_n_est_plus_publie_puis_reprend(self):
        payload = json.dumps(BMS_STATUS).encode()
        self.b.handle("santuario/bms/1/status", payload, now=0.0)
        with self.assertLogs("neomind-bridge", logging.WARNING):
            self.assertEqual(self.b.collect(now=31.0), [])
        with self.assertNoLogs("neomind-bridge", logging.WARNING):
            self.assertEqual(self.b.collect(now=41.0), [])  # signalé une seule fois
        self.b.handle("santuario/bms/1/status", payload, now=50.0)
        with self.assertLogs("neomind-bridge", logging.INFO) as logs:
            self.assertEqual(len(self.b.collect(now=51.0)), 1)
        self.assertIn("revenue", logs.output[0])

    def test_mppt_regroupe_les_topics(self):
        base = f"N/{PORTAL}/solarcharger/273/"
        self.b.handle(base + "Pv/V", venus(122.19000244140625), now=1.0)
        self.b.handle(base + "Yield/Power", venus(1407.43994140625), now=1.0)
        self.b.handle(base + "State", venus(252), now=2.0)
        self.b.handle(base + "Link/NetworkMode", venus(5), now=2.0)  # chemin non retenu
        out = self.b.collect(now=3.0)
        self.assertEqual(out, [("neomind/mppt/273",
                                '{"PvPower":1407.44,"PvVoltage":122.19,"State":252}')])

    def test_mppt_valeur_nulle_retire_le_champ(self):
        base = f"N/{PORTAL}/solarcharger/290/"
        self.b.handle(base + "Pv/V", venus(80.0), now=1.0)
        self.b.handle(base + "Pv/V", venus(None), now=2.0)
        with self.assertLogs("neomind-bridge", logging.WARNING) as logs:
            self.assertEqual(self.b.collect(now=3.0), [])  # plus aucune valeur : rien à publier
        self.assertIn("effacées par Venus", logs.output[0])
        self.b.handle(base + "Pv/V", venus(81.0), now=13.0)
        with self.assertLogs("neomind-bridge", logging.INFO) as logs:
            self.assertEqual(len(self.b.collect(now=14.0)), 1)
        self.assertIn("revenue", logs.output[0])

    def test_mppt_muet(self):
        self.b.handle(f"N/{PORTAL}/solarcharger/288/Pv/V", venus(90.0), now=0.0)
        with self.assertLogs("neomind-bridge", logging.WARNING) as logs:
            self.assertEqual(self.b.collect(now=121.0), [])
        self.assertIn("aucun message depuis 120 s", logs.output[0])

    def test_ordre_numerique_des_sources(self):
        for n in ("10", "2", "1"):
            self.b.handle(f"santuario/bms/{n}/status", json.dumps(BMS_STATUS).encode(), now=0.0)
        self.assertEqual([t for t, _ in self.b.collect(now=1.0)],
                         ["neomind/bms/1", "neomind/bms/2", "neomind/bms/10"])

    def test_messages_ignores_ou_invalides(self):
        self.b.handle("santuario/bms/x/status", b"{}", now=0.0)
        self.b.handle("santuario/bms/1/venus", b"{}", now=0.0)
        self.b.handle("N/autreportail/solarcharger/273/Pv/V", venus(1.0), now=0.0)
        self.b.handle("santuario/bms/1/status", b"pas du json", now=0.0)
        self.b.handle("santuario/bms/2/status", b"[1, 2]", now=0.0)
        self.b.handle(f"N/{PORTAL}/solarcharger/273/Pv/V", b"{", now=0.0)
        self.assertEqual(self.b.collect(now=1.0), [])
        self.assertEqual(self.b.stats_snapshot()["invalid"], 3)


class SetupCoherence(unittest.TestCase):
    """Les métriques déclarées à NeoMind = les champs publiés par la passerelle."""

    def test_bms(self):
        self.assertEqual([m[0] for m in setup.BMS_METRICS], list(nb.BMS_FIELDS))

    def test_mppt(self):
        self.assertEqual({m[0] for m in setup.MPPT_METRICS}, set(nb.MPPT_PATHS.values()))

    def test_types(self):
        ids = [t["device_type"] for t in setup.TYPES]
        self.assertEqual(ids, ["daly_bms", "victron_mppt", "xiao_door"])
        for t in setup.TYPES:
            self.assertFalse(t["commands"])
            self.assertIs(t["store_raw"], False)
        door = setup.TYPES[2]
        self.assertEqual(door["default_offline_timeout_secs"], 2400)
        self.assertEqual(setup.TYPES[0]["default_offline_timeout_secs"], 120)

    def test_doors_from_gateway_file(self):
        import tempfile
        declared = {
            "_comment": "ignoré",
            "C0:FF:EE:00:00:01": {"name": "Porte exemple", "profile": "xiao_door"},
            "c0:ff:ee:00:00:02": {"profile": "xiao_door"},
            "C0:FF:EE:00:00:03": {"name": "Autre capteur"},
        }
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False, encoding="utf-8") as f:
            json.dump(declared, f)
        try:
            doors = setup.load_doors(f.name)
        finally:
            pathlib.Path(f.name).unlink()
        self.assertEqual(doors, [
            ("xiao_door", "ble_c0ffee000001", "Porte exemple", "santuario/ble/c0ffee000001/frame"),
            ("xiao_door", "ble_c0ffee000002", "Porte XIAO 0002", "santuario/ble/c0ffee000002/frame"),
        ])


if __name__ == "__main__":
    unittest.main()
