#!/usr/bin/env python3
"""Régénère skills/criteria/ (SKILL.md + references/) à partir du référentiel embarqué dans rgaa-core.

Source unique : rgaa-core/data/rgaa-4.1.2/criteres.json (texte officiel RGAA 4.1.2)
et engine_plan.json (moteur propriétaire de chaque critère). Les fichiers produits ne doivent
jamais être édités à la main : plugin-contract.sh les régénère et échoue s'ils diffèrent.

Le tableau est coupé par thématique (references/theme-NN.md) : un seul bloc de 180 lignes dépasse
la limite d'analyse du scanner de sécurité de SkillEvaluator (résultat « incomplet », donc CI rouge).
Autres pièges du scanner : un mot ou un nom de fichier entre backticks est pris pour une commande
ou une référence à un fichier.

Usage : python3 -I gen-criteria-skill.py [--check]
"""
import json
import re
import sys
from pathlib import Path

PLUGIN = Path(__file__).resolve().parent.parent
DATA = PLUGIN.parent.parent / "crates" / "rgaa-core" / "data" / "rgaa-4.1.2"
OUT = PLUGIN / "skills" / "criteria"

ENGINE = {
    "AxeCore": "axe-core",
    "Deterministic": "Contrôles déterministes",
    "Holo": "Preuve + IA (revue humaine)",
    "Human": "Humain (pré-tri machine)",
}


def plain(md: str) -> str:
    text = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", md)
    return " ".join(text.replace("|", "\\|").split())


def render() -> dict[str, str]:
    """Chemin relatif à OUT -> contenu."""
    criteres = json.loads((DATA / "criteres.json").read_text(encoding="utf-8"))
    plan = {e["criterion_id"]: e for e in json.loads((DATA / "engine_plan.json").read_text(encoding="utf-8"))}
    counts: dict[str, int] = {}
    files: dict[str, str] = {}
    index: list[str] = []
    for topic in criteres["topics"]:
        n = topic["number"]
        lines = [f"## {n}. {topic['topic']}", "", "| Critère | Intitulé | Moteur | WCAG 2.1 |", "|---|---|---|---|"]
        for c in topic["criteria"]:
            crit = c["criterium"]
            cid = f"{n}.{crit['number']}"
            engine = plan[cid]["primary"]
            counts[engine] = counts.get(engine, 0) + 1
            wcag = []
            for ref in crit.get("references", []):
                wcag += [w.split(" ")[0] for w in ref.get("wcag", [])]
            lines.append(f"| {cid} | {plain(crit['title'])} | {ENGINE[engine]} | {', '.join(wcag) or '—'} |")
        name = f"references/theme-{int(n):02d}.md"
        files[name] = "\n".join(lines) + "\n"
        index.append(f"- [{n}. {topic['topic']}]({name})")
    total = sum(counts.values())
    rep = ["## Répartition par moteur", "", "| Moteur | Critères |", "|---|---|"]
    for key in ("AxeCore", "Deterministic", "Holo", "Human"):
        rep.append(f"| {ENGINE[key]} | {counts.get(key, 0)} |")
    rep.append(f"| **Total** | **{total}** |")
    files["references/repartition.md"] = "\n".join(rep) + "\n"
    index.append("- [Répartition par moteur](references/repartition.md)")
    files["SKILL.md"] = "\n".join([
        "---",
        "name: criteria",
        "description: Référence des 106 critères RGAA 4.1.2 — numéro, intitulé officiel, moteur qui porte le verdict, critères WCAG 2.1 associés. Use when the user asks what a criterion requires, how it is tested, or which criteria cover a topic.",
        "---",
        "",
        "<!-- Fichier généré à partir du référentiel RGAA embarqué — ne pas éditer à la main. -->",
        "",
        "# criteria — référentiel RGAA 4.1.2",
        "",
        "Intitulés : texte officiel du RGAA 4.1.2 (DINUM), sans les liens du glossaire. Pour la méthode",
        "officielle d'un test, appeler l'outil MCP `get_test_methodology` avec la clé du test (ex. « 1.2.3 ») :",
        "il retourne la méthode du RGAA, tirée des méthodologies officielles du RGAA (DISIC /",
        "accessibilite.numerique.gouv.fr, commit épinglé).",
        "",
        "**Moteur** : qui porte le verdict dans Holo-RGAA (plan des moteurs du référentiel). Le moteur ne dit pas le",
        "niveau d'automatisation de chaque test : un test *Assisté* rend toujours « review » (la machine",
        "collecte la preuve, un relecteur décide), quel que soit le moteur. Aucun intitulé de ce",
        "fichier ne doit être reformulé de mémoire : en cas de doute, citer le texte officiel.",
        "",
        "Un fichier par thématique ; lire celui du critère demandé :",
        "",
        *index,
        "",
    ])
    return files


def main() -> int:
    files = render()
    stale = sorted(p.relative_to(OUT).as_posix() for p in OUT.rglob("*") if p.is_file() and p.relative_to(OUT).as_posix() not in files)
    if "--check" in sys.argv:
        bad = [name for name, text in files.items() if not (OUT / name).exists() or (OUT / name).read_text(encoding="utf-8") != text]
        if bad or stale:
            print(f"skills/criteria/ n'est pas à jour ({', '.join(bad + stale)}) : lancer scripts/gen-criteria-skill.py", file=sys.stderr)
            return 1
        return 0
    for name, text in files.items():
        (OUT / name).parent.mkdir(parents=True, exist_ok=True)
        (OUT / name).write_text(text, encoding="utf-8")
    for name in stale:
        (OUT / name).unlink()
    return 0


if __name__ == "__main__":
    sys.exit(main())
