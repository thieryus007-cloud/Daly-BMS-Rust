"""python3 -m unittest contrib/pare-feu/test_pare_feu.py : ce qui décide, sans nftables."""
import importlib.util
import json
import os
import unittest

spec = importlib.util.spec_from_file_location("pf", os.path.join(os.path.dirname(os.path.abspath(__file__)), "santuario-pare-feu.py"))
pf = importlib.util.module_from_spec(spec)
spec.loader.exec_module(pf)
A, B = "02:00:00:00:00:0a", "00:00:5e:00:53:0b"
T = 1_800_000_000


class Essais(unittest.TestCase):
    def test_politique_douteuse_ignoree(self):
        self.assertEqual(pf.lire_politique(""), ("observation", 0, set()))
        self.assertEqual(pf.lire_politique("[1]"), ("observation", 0, set()))
        self.assertEqual(pf.lire_politique('{"mode":"ferme; flush ruleset","connus":["zz","0123456789",3]}'), ("observation", 0, {"0123456789"}))

    def test_fermeture(self):
        c = {pf.ident(A)}
        self.assertFalse(pf.decider("ferme", 0, set(), T), "aucun appareil connu : rien ne ferme")
        self.assertTrue(pf.decider("ferme", 0, c, T))
        self.assertTrue(pf.decider("essai", T + 1, c, T))
        self.assertFalse(pf.decider("essai", T, c, T), "un essai non confirmé se rouvre")
        self.assertFalse(pf.decider("observation", T + 9, c, T))

    def test_regles(self):
        r = pf.regles([A, "x; flush ruleset"], True)
        self.assertIn(A, r)
        self.assertNotIn("flush", r)
        self.assertLess(r.index("22, 53"), r.index("counter drop"))
        self.assertIn("counter accept", pf.regles([], False))
        self.assertNotIn("elements", pf.regles([], False))

    def test_releve_memoire_et_etat(self):
        s = json.dumps({"nftables": [{"metainfo": {}}, {"set": {"elem": [
            {"elem": {"val": {"concat": [A, 8100]}, "timeout": pf.DUREE_VU_S, "expires": pf.DUREE_VU_S - 30}},
            {"elem": {"val": {"concat": [B, 1883]}, "expires": pf.DUREE_VU_S - 5}},
            {"elem": {"val": {"concat": [B, 22]}, "expires": pf.DUREE_VU_S}}]}}]})
        v = pf.vus(s, T)
        self.assertEqual(v, {A: {8100: T - 30}, B: {1883: T - 5, 22: T}})
        connus = {pf.ident(A)}
        m = pf.memoriser({}, v, True, connus, T)
        self.assertNotIn("refuse", m[A])
        self.assertEqual(m[B]["refuse"], T - 5)
        d = pf.dire(B, m[B], connus, {B})
        self.assertEqual((d["connu"], d["privee"], d["present"], d["services"]), (False, False, True, ["Messagerie interne"]))
        self.assertTrue(pf.dire(A, m[A], connus, set())["privee"])
        self.assertNotIn(A, json.dumps(pf.dire(A, m[A], connus, set())))

    def test_memoire_bornee(self):
        m = {f"00:00:5e:00:{i // 256:02x}:{i % 256:02x}": {"premier": i, "dernier": i, "ports": {"80": i}} for i in range(pf.GARDES + 50)}
        premier = "00:00:5e:00:00:00"
        r = pf.memoriser(m, {}, False, {pf.ident(premier)}, T)
        self.assertEqual(len(r), pf.GARDES)
        self.assertIn(premier, r, "un appareil connu n'est jamais oublié")


if __name__ == "__main__":
    unittest.main()
