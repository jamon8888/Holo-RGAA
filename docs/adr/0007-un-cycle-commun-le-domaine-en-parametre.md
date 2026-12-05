# 0007 — Un cycle commun : le domaine en paramètre

- **Statut : proposé — à valider par le propriétaire**
- Contexte d'origine : [PRD Holo plateforme](../strategy/PRD-holo-plateforme.md) §0.2 (U-1), §5.1, §8.2 (F-CYC), §8.3 (F-VISD), §12 et annexe A.1 ; issues [#627](https://github.com/jamon8888/Holo-RGAA/issues/627) et [#626](https://github.com/jamon8888/Holo-RGAA/issues/626)
- Précise [ADR 0005](0005-un-moteur-des-plugins-de-domaine.md)

## Contexte

L'ADR 0005 retient un seul moteur MCP, avec des groupes d'outils regroupés par domaine (`a11y.*`, `deliv.*`, `secu.*`, `compte.*`…) et activés par les plugins agents et la licence. Le PRD plateforme U-1 propose de préciser cette décision : une agence suit un parcours commun aux domaines, et non une suite de parcours d'outils isolés ([ADR 0005](0005-un-moteur-des-plugins-de-domaine.md), décision et conséquences ; [PRD plateforme](../strategy/PRD-holo-plateforme.md) §0.2).

Le serveur MCP actuel expose déjà des outils nommés selon des tâches ou des domaines. Dans `rgaa-rs/crates/rgaa-mcp/src/server.rs`, `analyze` est décrit comme une analyse d'accessibilité RGAA, `audit_url` comme un audit RGAA, `remediate` comme une aide à la remédiation d'accessibilité, et `verify_fix` comme une vérification de correctifs d'accessibilité. Les outils `compte_list`, `compte_get`, `compte_create`, `compte_add_asset`, `compte_import` et `compte_brief` portent le parcours Compte. Le serveur expose aussi `igt` (déjà marqué `[DEPRECATED]` dans sa description), `get_audit_result`, `source_map`, `list_criteria`, `get_test_methodology`, `list_analysis_plugins`, `run_analysis_plugin` et `lint_static` (`rgaa-rs/crates/rgaa-mcp/src/server.rs`, déclarations `#[tool]`). La liste `tools/list` mesurée dans le PRD comprend 18 outils, dont ces noms (§7.1 et annexe A.2).

Le PRD décrit le cycle cible ainsi : Capturer (`capture`), Auditer (`audit` avec `domains[]`), Évaluer (`evaluate`), Recommander (`recommend`), Remédier (`remediate`, `source_map`), Vérifier (`verify`), puis Suivre (`watch`). Il maintient séparément des outils transverses comme `list_criteria`, `list_controls`, `get_test_methodology`, `lint_static`, `compte_*`, `get_audit_result` et `list_audit_results` ([PRD plateforme](../strategy/PRD-holo-plateforme.md) §5.1). La liste cible du PRD n'est donc pas la liste exposée aujourd'hui dans `tools/list`.

## Décision proposée

Adopter, sous réserve de validation du propriétaire, un cycle commun aux domaines : **Capturer → Auditer → Évaluer → Recommander → Remédier → Vérifier → Suivre**. Les outils MCP principaux correspondent aux verbes de ce cycle ; le domaine est transmis comme paramètre `domains` et chaque domaine demandé est soumis à la licence. Un domaine non couvert est refusé avec la `Feature` manquante (U-1 et F-CYC-1 du [PRD plateforme](../strategy/PRD-holo-plateforme.md) §0.2 et §8.2).

Une capture sert les domaines demandés et leurs preuves sont réunies dans un même bundle ; un audit multi-domaines ne répète pas la visite d'une page (F-CYC-2, §8.2). Les domaines non calibrés rendent compte de leur maturité et de leurs preuves, sans taux (F-CYC-4, §8.2). Cette décision ne fixe ni les noms finaux des outils ni les modalités détaillées de la licence, que le PRD laisse ouverts.

Les outils actuels concernés restent disponibles comme alias dépréciés pendant une version. Les skills existants doivent continuer à passer SkillEvaluator Tier 1 sans modification (F-CYC-3, §8.2). La durée et le calendrier de cette dépréciation restent à préciser conformément à Q-U1.

La famille initiale envisagée par le PRD est « Visibilité du site » : `a11y`, `eco`, `perf` et `seo`. L'accessibilité existe déjà ; éco-conception, performance structurelle et SEO technique restent à construire selon l'état indiqué en §5.2. Le domaine `seo` décrit par F-VISD-4 comprend les statuts, redirections, liens cassés, données structurées, robots et lecture de `llms.txt`, sans score de « visibilité IA » ([PRD plateforme](../strategy/PRD-holo-plateforme.md) §5.2, §8.3). L'issue #626 suit cette exigence ; elle est prévue au jalon J1, après les travaux J0 listés au §12 et dans l'annexe A.1.

## Conséquences

- L'ADR 0005 est précisée : les plugins de domaine restent des plugins agents, mais les actions principales du moteur suivent le cycle partagé et reçoivent le domaine en paramètre. La licence ouvre les domaines demandés, au lieu de faire dépendre la forme des outils d'un groupe distinct par domaine (ADR 0005, décision ; PRD plateforme, U-1 et F-CYC-1).
- Les outils d'accessibilité existants tels que `analyze`, `audit_url`, `remediate` et `verify_fix` devront être adaptés ou conservés comme alias dépréciés, selon F-CYC-3. Le PRD exige la compatibilité des skills existants avec SkillEvaluator Tier 1 sans modification ; il ne prescrit pas ici le mécanisme de migration (PRD plateforme §8.2).
- La vérification de licence doit couvrir chaque valeur de `domains` et signaler la `Feature` absente en cas de refus (F-CYC-1). Le code actuel possède des vérifications par outil (`self.admit("analyze")`, `self.admit("audit_url")`, etc.) dans `rgaa-rs/crates/rgaa-mcp/src/server.rs`; leur correspondance avec une licence par domaine reste à établir dans l'implémentation.
- #627 suit les outils du cycle avec `domains` et les alias dépréciés ; #626 suit le domaine SEO technique. Le PRD place F-CYC-1/2 et F-VISD-1/2 au jalon J0, puis F-VISD-3/4/5, dont le SEO, au jalon J1 (§12 ; annexe A.1).
- L'ADR ne modifie pas le rôle du plugin Compte. Le PRD conserve `compte_*` comme outils transverses et U-6 place le parcours agence dans le plugin Compte (PRD plateforme §0.2, §5.1 et §8.4).

## Alternatives écartées

1. **Conserver un groupe principal d'outils par domaine**, comme le modèle décrit dans l'ADR 0005 (`a11y.*`, `deliv.*`, `secu.*`, `compte.*`). Le PRD écarte cette organisation pour les outils du cycle parce que les onze jeux d'outils multiplient skills, tests et erreurs d'agent ; il retient plutôt le parcours commun d'une agence (PRD plateforme, U-1). Les plugins de domaine de l'ADR 0005 restent en place ; seule l'organisation des outils du cycle évolue.
2. **Créer un serveur MCP distinct par domaine.** L'ADR 0005 écarte cette option : captures dupliquées, navigateurs multiples, preuves réparties et coût de paquets plus élevé. U-1 ne propose pas de revenir à cette architecture (ADR 0005, « Alternative écartée »).
3. **Remplacer les outils actuels immédiatement et supprimer les alias.** Écarté par F-CYC-3, qui demande le maintien des outils actuels comme alias pendant une version et la compatibilité des skills existants avec SkillEvaluator Tier 1 sans modification (PRD plateforme §8.2).

## Questions ouvertes

- Quels sont les noms canoniques des outils du cycle (`audit` ou `holo_audit`, par exemple) et quel est le calendrier de dépréciation des alias ? Q-U1 du PRD plateforme.
- Quelle est la durée exacte de « pendant une version » pour les alias, et comment annoncer leur retrait aux plugins agents ? F-CYC-3 demande une version sans en définir la règle de versionnement.
- Comment la licence associe-t-elle chaque valeur de `domains` à une `Feature`, et quelle forme précise prend le refus ? F-CYC-1 fixe le résultat attendu, pas le contrat détaillé.
- `Rapporter` et `report` figurent dans la table du cycle du §5.1, mais pas dans la séquence U-1 à sept étapes ni dans F-CYC-1 à 3. Le rapport reste-t-il une étape du cycle ou un outil transversal ?
- Quels outils actuels deviennent des alias de verbes du cycle, et lesquels restent transverses ? Le PRD donne une liste d'outils transverses au §5.1, mais le périmètre de migration est à confirmer avec les noms et schémas retenus.
- Le PRD associe la famille Visibilité aux étapes J0 et J1. Son ouverture par domaine dans la licence doit-elle suivre ces mêmes jalons ? Le PRD ne fixe pas explicitement le calendrier de licence par domaine.

## Références

- [PRD Holo plateforme](../strategy/PRD-holo-plateforme.md) : U-1 (§0.2), cycle et domaines (§5.1–5.2), F-CYC (§8.2), F-VISD (§8.3), jalons (§12), Q-U1 (§14), backlog (annexe A.1).
- [ADR 0005 — Une suite de plugins de domaine sur un seul moteur MCP](0005-un-moteur-des-plugins-de-domaine.md).
- [GLOSSARY.md](../../GLOSSARY.md) : « Plugin agent » et « Plugin de domaine ».
- [Issue #627 — outils du cycle avec `domains` et alias dépréciés](https://github.com/jamon8888/Holo-RGAA/issues/627).
- [Issue #626 — domaine SEO technique et lisibilité par les moteurs IA](https://github.com/jamon8888/Holo-RGAA/issues/626).
- Catalogue MCP observé dans `rgaa-rs/crates/rgaa-mcp/src/server.rs` (`#[tool]`, `tool_router_impl!`) ; types de requête et modules dans `rgaa-rs/crates/rgaa-mcp/src/tools/`.
