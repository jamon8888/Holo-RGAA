# 0006 — Les plugins agents sont évalués par NVIDIA SkillEvaluator, les sorties du moteur par nos comptes dorés

- Statut : accepté (2026-12-02)
- Contexte d'origine : [PRD Holo Compte](../strategy/PRD-holo-compte-agences-esn.md) §0.3 et F-EVAL ; [ADR 0005](0005-un-moteur-des-plugins-de-domaine.md) (suite de plugins de domaine)

## Contexte

Holo devient une suite d'une douzaine de plugins agents (un par domaine, plus le plugin Compte), et le J3 prévoit des
plugins écrits par les agences. Le dépôt a un contrôle déterministe des skills et un rejeu cassette-only des réponses
LLM dans `rgaa-test-corpus`, mais aucun runner complet qui vérifie les verdicts finaux d'un agent. La revue v3.1 du PRD
citait déjà SkillEvaluator (Tier 3 reporté en M2).

[NVIDIA SkillEvaluator](https://github.com/NVIDIA/SkillEvaluator) (Apache-2.0, v1.4.0 sur GitHub et 1.3.1 sur PyPI au
2026-12-02, support « Experimental ») évalue les skills et plugins en trois niveaux indépendants :
- **Tier 1**, sans clé de modèle : qualité, schéma, licence, PII, Unicode, sécurité (SkillSpector, Gitleaks, Bandit),
  et **Harness Check**, qui vérifie que Claude Code, Codex et cinq autres agents chargent bien chaque skill ;
- **Tier 2** : recouvrement entre skills, y compris d'un plugin à l'autre (`--catalog`) ;
- **Tier 3** : évaluation en direct dans un bac à sable, avec et sans la skill, pour mesurer ce qu'elle apporte ; les
  serveurs MCP d'une skill s'y déclarent dans `evals/environment/mcp_servers.toml`.

Mesure du 2026-12-02 (1.3.1, sans clé) : les 16 skills de `rgaa-consultant`, celles de `acces-accessibility` et de
`rgaa-codex` sont chargées par les 7 agents profilés ; scores de qualité 86 à 93/100 (seuil 70) ; Tier 1 sur
`skills/audit` : 9 contrôles sur 9 réussis, 4 sans objet, 4 remarques de schéma (dont « section Instructions absente »).

## Décision

On distingue deux évaluations et on n'en écrit qu'une :
- **SkillEvaluator évalue les plugins agents** (skills, agents, commandes) : Tier 1 bloquant en CI sur chaque plugin
  de la suite ; Tier 2 sur le catalogue de la suite dès qu'elle compte trois plugins de domaine ; Tier 3 pour mesurer
  l'apport de chaque plugin, sur des tâches tirées des comptes dorés, d'abord sans bloquer.
- **Nos comptes dorés et `cassette.rs` évaluent les sorties du moteur** (verdicts, opportunités, prix, preuves) :
  SkillEvaluator ne sait rien de la justesse d'un verdict RGAA ni d'une règle d'opportunité (ADR 0004).

La version de SkillEvaluator est épinglée ; un plugin écrit par une agence (J3) doit passer le Tier 1 avant toute
publication sur la place de marché.

## Conséquences

- La CI gagne une chaîne Python (3.12+) et des scanners ; ils ne servent qu'au dépôt, jamais au produit livré.
- Tier 2 et Tier 3 appellent un fournisseur de modèle : ils ne reçoivent que le texte des skills (déjà public) et des
  tâches construites sur les comptes dorés (fictifs), **jamais de données d'un compte client**.
- Le statut « Experimental » de l'outil impose l'épinglage et une revue à chaque montée de version.

## Alternative écartée

Écrire notre propre harnais d'évaluation de plugins. Écartée : SkillEvaluator couvre déjà la compatibilité de
chargement par agent, la sécurité des skills, le recouvrement entre plugins et l'évaluation en bac à sable avec
serveurs MCP ; refaire cela coûterait plus que l'intégrer, et le résultat serait moins comparable.
