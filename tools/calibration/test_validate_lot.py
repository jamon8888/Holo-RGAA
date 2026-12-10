#!/usr/bin/env python3
"""Tests de `validate_lot.py`, sur un lot jouet généré en mémoire.

Le lot jouet suit le protocole : 39 cartes (la taille de référence de l'issue #354),
des verdicts attendus équilibrés, 4 ancres dont une factuellement fausse, et une
justification sur chaque carte, verdict favorable compris.

    python3 -m unittest test_validate_lot -v        # depuis tools/calibration/, stdlib seule
"""
import json, os, subprocess, sys, tempfile, unittest

import validate_lot

HERE = os.path.dirname(os.path.abspath(__file__))
N = 39
ATTENDU = validate_lot.ATTENDU


def lot_jouet(n=N, p_count=None, anchors=4, fausse=True):
    """Clé jouet : alternance P/N, ou `p_count` premières cartes pertinentes."""
    key = {}
    for i in range(1, n + 1):
        q = f"j{i:02d}"
        p = "P" if (i % 2 if p_count is None else i <= p_count) else "N"
        is_anchor = i <= anchors
        kind = "test"
        if is_anchor:
            kind = "factuellement faux (ancre)" if fausse and i == 1 else "renvoi vide (ancre)"
        key[q] = {"id": f"J{i:03d}", "pred": p, "kind": kind, "anchor": is_anchor}
    return key


def etiquettes(key, sans_comment=(), retournes=()):
    """Export jouet conforme, sauf les cartes explicitement défectueuses."""
    out = {}
    for q, v in key.items():
        verdict = ATTENDU[v["pred"]]
        if q in retournes:
            verdict = "non_pertinent" if verdict == "pertinent" else "pertinent"
        out[q] = {"qid": q, "verdict": verdict,
                  "comment": "" if q in sans_comment else f"motif {q}"}
    return out


def noms(checks):
    return {nom for nom, ok, _ in checks if not ok}


class LotJouet(unittest.TestCase):
    def test_le_lot_jouet_est_conforme_et_affiche_kappa_et_ic95(self):
        checks = validate_lot.check(lot_jouet(), etiquettes(lot_jouet()))
        self.assertFalse(noms(checks), f"contrôles en échec : {sorted(noms(checks))}")
        accord = [c for c in checks if c[0] == "accord / règle"][0][2]
        self.assertIn("IC95 [", accord)
        self.assertIn("kappa = +1.00", accord)

    def test_justification_obligatoire_y_compris_sur_une_carte_favorable(self):
        key = lot_jouet()
        j01 = key["j01"]["pred"]  # 'P' : une carte dont le verdict est favorable
        self.assertEqual(j01, "P")
        checks = validate_lot.check(key, etiquettes(key, sans_comment=("j01",)))
        self.assertEqual(noms(checks), {"justification"})
        self.assertIn("j01", [c for c in checks if c[0] == "justification"][0][2])

    def test_un_lot_trop_desequilibre_est_refuse(self):
        # 28/39 = 71 % : le repère trivial du lot C, trop déséquilibré pour discriminer.
        key = lot_jouet(p_count=28)
        checks = validate_lot.check(key, etiquettes(key))
        self.assertEqual(noms(checks), {"équilibre"})

    def test_il_faut_au_moins_quatre_ancres_dont_une_factuellement_fausse(self):
        for kwargs in ({"anchors": 3}, {"fausse": False}):
            with self.subTest(**kwargs):
                key = lot_jouet(**kwargs)
                checks = validate_lot.check(key, etiquettes(key))
                self.assertEqual(noms(checks), {"ancres"})

    def test_un_lot_trop_petit_est_refuse_meme_equilibre(self):
        key = lot_jouet(n=12)
        checks = validate_lot.check(key, etiquettes(key))
        self.assertEqual(noms(checks), {"taille / IC95"})

    def test_une_carte_sans_verdict_est_signalee(self):
        key = lot_jouet()
        labels = etiquettes(key)
        del labels["j02"]
        labels["j03"]["verdict"] = None
        checks = validate_lot.check(key, labels)
        self.assertEqual(noms(checks), {"couverture"})
        detail = [c for c in checks if c[0] == "couverture"][0][2]
        self.assertIn("j02", detail)
        self.assertIn("j03", detail)

    def test_une_etiquette_hors_du_lot_est_signalee_sans_planter(self):
        key = lot_jouet()
        labels = etiquettes(key)
        labels["zz"] = {"qid": "zz", "verdict": "pertinent", "comment": "motif zz"}
        checks = validate_lot.check(key, labels)
        self.assertEqual(noms(checks), {"couverture"})
        self.assertIn("zz", [c for c in checks if c[0] == "couverture"][0][2])

    def test_kappa_et_ic95_entre_deux_etiqueteurs(self):
        key = lot_jouet()
        second = etiquettes(key, retournes=("j01", "j02"))
        checks = validate_lot.check(key, etiquettes(key), second)
        self.assertFalse(noms(checks))
        detail = [c for c in checks if c[0] == "accord inter-étiqueteurs"][0][2]
        self.assertIn("IC95 [", detail)
        self.assertNotIn("kappa = +1.00", detail)

    def test_composition_seule_avant_etiquetage(self):
        checks = validate_lot.check(lot_jouet())
        self.assertEqual([c[0] for c in checks], ["taille / IC95", "équilibre", "ancres"])
        self.assertFalse(noms(checks))


class LigneDeCommande(unittest.TestCase):
    def test_code_de_sortie_reflete_le_verdict(self):
        with tempfile.TemporaryDirectory() as tmp:
            key = lot_jouet()
            kp = os.path.join(tmp, "key.json")
            lp = os.path.join(tmp, "labels.json")
            with open(kp, "w", encoding="utf-8") as f:
                json.dump(key, f)
            with open(lp, "w", encoding="utf-8") as f:
                json.dump({"labels": list(etiquettes(key).values())}, f)
            cmd = [sys.executable, "validate_lot.py", "--key", kp, "--labels", lp]
            ok = subprocess.run(cmd, cwd=HERE, capture_output=True, text=True)
            self.assertEqual(ok.returncode, 0, ok.stdout + ok.stderr)
            self.assertIn("Lot CONFORME", ok.stdout)

            labels = etiquettes(key, sans_comment=("j01",))
            with open(lp, "w", encoding="utf-8") as f:
                json.dump({"labels": list(labels.values())}, f)
            bad = subprocess.run(cmd, cwd=HERE, capture_output=True, text=True)
            self.assertEqual(bad.returncode, 1, bad.stdout + bad.stderr)
            self.assertIn("Lot NON CONFORME", bad.stdout)
            self.assertIn("justification", bad.stdout)


if __name__ == "__main__":
    unittest.main()
