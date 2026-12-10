#!/usr/bin/env python3
"""Contrôle de composition d'un lot de calibration, avant et après étiquetage.

Résumé opérationnel : `docs/eval/calibration-protocole.md`.
Protocole détaillé : `docs/specs/calibration-protocol.md`.

    python3 validate_lot.py --key lot/key.json [--labels etiquettes.json] [--labels2 autres.json]

Quatre contrôles sont bloquants et portent sur le lot lui-même : taille/IC95,
équilibre, ancres, justification. L'accord (kappa de Cohen) et les intervalles de
Wilson sont affichés pour décider de la mesure ; l'admission d'un modèle reste à
`score.py`, qui applique le seuil d'admission complet.
"""
import argparse, json, sys

from score import VERDICTS, kappa, wilson
from sheet import MIN_JUSTIFICATION

# Seuils du protocole détaillé (§3) — la référence de l'issue #354 est 39 cartes,
# taille pour laquelle l'accord de 85 % donne un IC95 de [70 % ; 93 %].
MIN_CARDS = 36
MAX_TRIVIAL = 0.60
MIN_ANCHORS = 4
ATTENDU = {"P": VERDICTS[0], "N": VERDICTS[1]}


def _json(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def _labels(path):
    """Indexe un export de feuille par `qid`."""
    return {l["qid"]: l for l in _json(path)["labels"]}


def check(key, labels=None, labels2=None):
    """Contrôle un lot. Renvoie une liste `(nom, bloquant, détail)`.

    `key` est la clé de correction `{qid: {pred, anchor, kind}}`. `labels` et
    `labels2` sont des exports indexés par `qid`. Sans étiquettes, seuls les
    contrôles de composition sont possibles ; les autres sont ajoutés dès que
    `labels` est fourni. Les contrôles d'accord ne sont jamais bloquants : un
    écart entre l'humain et la règle est une information sur la règle, pas une
    faute d'étiquetage.
    """
    n = len(key)
    preds = [ATTENDU.get(v.get("pred")) for v in key.values()]
    tranches_pred = [p for p in preds if p in VERDICTS]
    major = max((tranches_pred.count(v) for v in VERDICTS), default=0)
    triv = major / n if n else 1.0
    lo_triv, hi_triv = wilson(major, n)
    lo_parfait, _ = wilson(n, n)
    checks = [
        ("taille / IC95", n >= MIN_CARDS,
         f"{n} cartes ; IC95 d'un accord parfait [{lo_parfait:.0%} ; 100 %] contre "
         f"repère trivial [{lo_triv:.0%} ; {hi_triv:.0%}] ; minimum {MIN_CARDS}"),
        ("équilibre", bool(n) and triv <= MAX_TRIVIAL,
         f"verdict attendu majoritaire {major}/{n} = {triv:.0%} (plafond {MAX_TRIVIAL:.0%})"),
    ]

    anchors = [v for v in key.values() if v.get("anchor")]
    fausses = [v for v in anchors if "faux" in str(v.get("kind", "")).lower()]
    checks.append(("ancres", len(anchors) >= MIN_ANCHORS and bool(fausses),
                   f"{len(anchors)} ancres dont {len(fausses)} factuellement fausse(s) "
                   f"(minimum {MIN_ANCHORS}, dont une fausse)"))

    if labels is None:
        return checks

    # Un `qid` hors de la clé (export d'un autre lot) ne doit ni planter ni compter.
    inconnues = sorted(set(labels) - set(key))
    labels = {q: l for q, l in labels.items() if q in key}
    H = {q: l for q, l in labels.items() if l.get("verdict") in VERDICTS}
    manquants = sorted(set(key) - set(labels))
    sans_verdict = sorted(q for q, l in labels.items() if l.get("verdict") not in VERDICTS)
    checks.append(("couverture", not manquants and not sans_verdict and not inconnues,
                   f"{len(H)}/{n} cartes tranchées"
                   + (f" ; sans verdict : {', '.join(sans_verdict)}" if sans_verdict else "")
                   + (f" ; absentes de l'export : {', '.join(manquants)}" if manquants else "")
                   + (f" ; hors du lot : {', '.join(inconnues)}" if inconnues else "")))

    sans_justif = sorted(q for q, l in H.items()
                         if len((l.get("comment") or "").strip()) < MIN_JUSTIFICATION)
    checks.append(("justification", not sans_justif,
                   f"justification d'au moins {MIN_JUSTIFICATION} caractères sur chaque carte, "
                   f"verdict favorable compris"
                   + (f" ; manquante sur : {', '.join(sans_justif)}" if sans_justif else "")))

    paires = [(ATTENDU[key[q].get("pred")], H[q]["verdict"]) for q in H
              if ATTENDU.get(key[q].get("pred")) in VERDICTS]
    n_p = len(paires)
    agree = sum(1 for a, b in paires if a == b)
    lo, hi = wilson(agree, n_p)
    disjoint = lo > hi_triv
    checks.append(("accord / règle", True,
                   f"{agree}/{n_p} = {(agree / n_p if n_p else 0):.0%} IC95 [{lo:.0%} ; {hi:.0%}], "
                   f"kappa = {kappa(paires):+.2f} ; repère trivial [{lo_triv:.0%} ; {hi_triv:.0%}] "
                   f"({'intervalles disjoints' if disjoint else 'intervalles recouvrants'})"))

    if labels2 is not None:
        J = {q: l["verdict"] for q, l in labels2.items() if l.get("verdict") in VERDICTS}
        p2 = [(H[q]["verdict"], J[q]) for q in H if q in J]
        ok2 = sum(1 for a, b in p2 if a == b)
        lo2, hi2 = wilson(ok2, len(p2))
        checks.append(("accord inter-étiqueteurs", True,
                       f"{ok2}/{len(p2)} = {(ok2 / len(p2) if p2 else 0):.0%} "
                       f"IC95 [{lo2:.0%} ; {hi2:.0%}], kappa = {kappa(p2):+.2f}"))
    return checks


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--key", required=True, help="clé de correction {qid: {pred, anchor, kind}}")
    ap.add_argument("--labels", help="export de la feuille d'étiquetage")
    ap.add_argument("--labels2", help="second étiqueteur, en aveugle")
    a = ap.parse_args()
    key = _json(a.key)
    H = _labels(a.labels) if a.labels else None
    J = _labels(a.labels2) if a.labels2 else None
    checks = check(key, H, J)
    for nom, ok, detail in checks:
        print(f"{'ok   ' if ok else 'ÉCHEC'} {nom} : {detail}")
    conforme = all(c[1] for c in checks)
    print(f"\nLot {'CONFORME' if conforme else 'NON CONFORME'}. Les accords sont affichés, "
          "non jugés : l'admission d'un modèle appartient à score.py.")
    if not conforme:
        sys.exit(1)


if __name__ == "__main__":
    main()
