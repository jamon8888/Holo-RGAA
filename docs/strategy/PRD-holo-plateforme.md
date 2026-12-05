# PRD — Holo : une plateforme MCP unifiée pour les agences, de l'audit à la recommandation

| | |
|---|---|
| **Statut** | **v1 brouillon** (2026-12-04). Document chapeau : il **réunit** le [PRD Europe](PRD-holo-rgaa-europe.md) (socle d'audit, pilote M1) et le [PRD Holo Compte](PRD-holo-compte-agences-esn.md) (agences et ESN), et y ajoute l'**état réel du code mesuré le 2026-12-04**. Il ne réécrit pas leurs exigences : il les range dans un modèle commun et dit lesquelles passent en premier. Les questions encore ouvertes restent ouvertes (§14). |
| **Portée** | Vision, modèle de plateforme, architecture, ordre des domaines, état réel et dette bloquante, jalons. |
| **Entrées** | PRD Europe v3 · PRD Holo Compte v1.8 · [domaines cibles](domaines-cibles-et-ameliorations.md) · [socle d'audits métiers](socle-audits-metiers-agences-esn.md) · cartes Wayfinder ([PRD unique](../wayfinder/map-prd-unique-v3.1.md), [Holo Compte](../wayfinder/map-holo-compte.md)) · ADR 0004 à 0007 · [rapport de débogage du 2026-12-04](../audits/bugs-rgaa-mcp-2026-12-04.md) · **issues et PR GitHub ouvertes au 2026-12-04** (149 issues, PR #616 ; `origin/master` @ `be38f8d`), rapprochées en §7, §8 et l'annexe A. |
| **Vocabulaire** | `GLOSSARY.md`, plus les termes de ce document : *Cycle*, *Étape du cycle*, *Domaine*, *Famille de domaines*, *Visibilité du site*, *Mode Local*, *Mode Instance*. |

Convention de preuve, reprise du PRD Europe : **[code]** constaté dans le dépôt · **[mesure]** mesuré · **[débogage]** constaté pendant le débogage du 2026-12-04 · **[recherche]** note de recherche · **[hypothèse]** à valider · **[ouvert]** sans réponse.

---

## 0. Décisions

### 0.1 Décisions héritées (inchangées)

| Source | Décisions | Rappel |
|---|---|---|
| PRD Europe | D1 à D9 | Offres Souveraine et Confort ; l'agent guide, l'humain décide hors bande ; crédits à plafond dur ; pilote M1 sur cabinets d'audit RGAA/EAA ; Mistral Large 4 juge par défaut ; taux de réouverture ; alimenter Ara ; pas de démonstration avant les correctifs de D9 |
| PRD Holo Compte | DC-1 à DC-12, S-1 à S-6, hc-06 à hc-09 | Instance gérée par agence (Confort, OVHcloud UE) ; BYOK par défaut ; une page de revue à trois files ; paliers, unité = compte client suivi ; nom Annalysa (antériorité en cours) |
| ADR | [0004](../adr/0004-le-modele-ne-chiffre-pas-les-opportunites.md), [0005](../adr/0005-un-moteur-des-plugins-de-domaine.md), [0006](../adr/0006-skillevaluator-evalue-les-plugins.md) | Le modèle ne chiffre pas ; un seul moteur MCP ; SkillEvaluator évalue les plugins |

### 0.2 Décisions nouvelles (2026-12-04)

| ID | Décision | Pourquoi |
|---|---|---|
| **U-1** | **Un cycle commun à tous les domaines** : Capturer → Auditer → Évaluer → Recommander → Remédier → Vérifier → Suivre. Les outils MCP sont **les verbes du cycle** ; le **domaine est un paramètre**, ouvert par la licence. Voir [ADR 0007](../adr/0007-un-cycle-commun-le-domaine-en-parametre.md), qui précise l'ADR 0005. | Onze jeux d'outils `a11y.*`, `deliv.*`… multiplient les skills, les tests et les erreurs d'agent ; une agence vend un parcours, pas onze outils |
| **U-2** | **La première famille de domaines est la « Visibilité du site »** : accessibilité (existant), éco-conception RGESN, performance structurelle, SEO technique et lisibilité par les moteurs IA. | Une seule capture les nourrit toutes ; c'est la vague V1 des [domaines cibles](domaines-cibles-et-ameliorations.md) §6 ; le RGESN est le référentiel le plus proche du RGAA ([socle](socle-audits-metiers-agences-esn.md) §5). Le développement a **déjà commencé dans ce sens** : #608 à #612 ouvertes le 2026-12-04, PR #616 (capture réseau), #615 fusionnée (identifiants qualifiés) |
| **U-3** | **Un seul contrat de stockage, deux modes** : *Mode Local* (SQLite au schéma aligné sur Postgres, palier gratuit) et *Mode Instance* (API + Postgres de l'instance, Confort). Le même contrat sert le MCP stdio, le MCP HTTP, le CLI et le TUI. | Constat [débogage] : aujourd'hui, le MCP n'enregistre rien, le TUI a son SQLite et l'API son Postgres, sans lien |
| **U-4** | **Un plugin socle déclare le moteur une seule fois** ; les plugins de domaine et le plugin Compte n'ont pas de `.mcp.json`. | Constat [débogage] : deux plugins installés lancent deux moteurs, chacun avec son budget de navigateurs |
| **U-5** | **Un jalon J-1 « Assainissement » précède tout le reste** : constats B1 à B11 (§7), dont trois déjà suivis en issues (#613, #560, #244), écoute par défaut de l'API (prd-04, reste de F-ASN-8), stockage des secrets. | Sans lui, un audit multi-pages échoue après la première analyse, et rien n'est conservé |
| **U-6** | **Le parcours agence vit dans le plugin Compte**, organisé par persona (§4) et par étape du cycle (§5). | ADR 0005 et hc-09 : comptes clients, catalogue et brief relèvent du Compte |

**Ce qui change dans les jalons du PRD Holo Compte** : J0a y commençait par la délivrabilité et la sécurité passive (PRD Compte §12). Avec U-2, **la famille Visibilité passe devant** ; délivrabilité et sécurité passive glissent d'un jalon. hc-08 (capacité) reste la contrainte : le socle commun d'abord, M1 inchangé. [ouvert] À confirmer par prd-05.

---

## 1. Résumé

Holo donne aux **agences digitales et aux ESN** un seul moteur, branché dans leurs agents (Claude, Codex, navigateur), qui **mesure** le site d'un client sur plusieurs domaines, **prouve** chaque constat, **fait décider** les points de jugement par un humain, puis **transforme** les constats en recommandations, en correctifs vérifiés et en propositions commerciales chiffrées par le catalogue de l'agence.

La première offre couvre la **visibilité du site** : est-il accessible (RGAA/EAA), sobre (RGESN), rapide par construction, et lisible par les moteurs de recherche et les moteurs de réponse IA ? Une seule visite du site alimente les quatre domaines.

---

## 2. Problème

1. **Pour l'agence** : chaque domaine a son outil, son format de rapport et sa méthode. L'agence ne sait pas relier un constat technique à ce qu'elle peut vendre, ni prouver ce qu'elle affirme devant le client. [recherche, [étude](etude-existant-offres-agences-esn.md)]
2. **Pour le produit, aujourd'hui** [débogage] : le moteur d'accessibilité est solide, mais il est **morcelé**. Trois stockages sans lien, deux moteurs lancés par deux plugins, un audit multi-pages qui échoue après la première analyse, et un parcours qui ne dit pas qui fait quoi. Le détail est en §7.

---

## 3. Objectifs et non-objectifs

**Objectifs**
- O-1 : un utilisateur d'agence réalise un **audit Visibilité complet** (quatre domaines) d'un site client, de l'offre au rapport, dans un seul parcours guidé.
- O-2 : chaque constat présenté au client remonte à une **preuve hachée** et, pour un jugement, à une **décision de revue** (R1 à R8).
- O-3 : chaque recommandation chiffrée vient du **catalogue validé** de l'agence (R9).
- O-4 : un audit lancé depuis n'importe quelle surface (MCP, CLI, TUI, API) est **conservé et relisible** (U-3).
- O-5 : ajouter un domaine = ajouter ses contrôles et un plugin de skills, **sans nouvel outil MCP** (U-1).

**Non-objectifs** : ceux des deux PRD (analytics sociaux, pilotage de campagnes, base de leads ; pas de score de « visibilité IA » ni de positions dans les réponses des assistants, cf. [recommandations](recommandations-metiers-agences.md) §2.2) ; pas de Core Web Vitals tirés d'Obscura (R14).

---

## 4. Personas et rôles

| Persona | Source | Ce qu'il fait dans le cycle | Ce qu'il refuse |
|---|---|---|---|
| **Dirigeant d'agence** | PRD Compte §4 | Valide le catalogue et les prix ; reçoit le brief et décide de la proposition | Paramétrer un outil ; un chiffre faux devant un client |
| **Chef de projet / account manager** | PRD Compte §4 | Crée le compte client, cadre l'audit, trie, livre le rapport | Faux positifs |
| **Auditeur·rice** (et rôle *Relecteur*) | PRD Europe §4, hc-07 | Conduit l'audit, réalise les tests manuels, pose les décisions de revue, signe | Un verdict de modèle présenté comme une décision |
| **Développeur intégrateur** | PRD Compte §4, PRD Europe §4 | Applique les correctifs validés en PR, fait vérifier | Un correctif appliqué sans revue |
| **Agent de service public novice** (DSI publique) | Epic [#566](https://github.com/jamon8888/Holo-RGAA/issues/566), [#567](https://github.com/jamon8888/Holo-RGAA/issues/567) | Conduit lui-même l'audit de son service, assisté pas à pas, puis publie la déclaration | Une fausse confiance : un statut proposé qui passe pour une décision |
| **Compte client** (destinataire) | PRD Compte §4 | Reçoit rapport, déclaration, brief | Jargon, alarmisme |
| Responsable conformité, Lead DevOps, Admin de compte, Partenaire cabinet, Directeur de BU et Ingénieur d'affaires ESN | Deux PRD | Inchangés ; ESN au jalon J2 | — |

Le *Relecteur* est un **rôle**, pas un persona : tout membre authentifié de l'agence peut l'endosser (hc-07).

Les deux personas du pilote de parcours ([#566](https://github.com/jamon8888/Holo-RGAA/issues/566)) sont **novices** : l'agent de service public et l'auditeur d'agence. Le parcours guidé (F-PAR) est donc conçu pour quelqu'un qui ne connaît pas l'ordre des outils ni le RGAA, ce qui rejoint l'objectif de l'epic [#562](https://github.com/jamon8888/Holo-RGAA/issues/562).

---

## 5. Le modèle de plateforme

### 5.1 Le cycle

| Étape | Ce que fait le moteur | Ce que fait l'humain | Outil MCP (U-1) | Exigences d'origine |
|---|---|---|---|---|
| **Capturer** | Une visite : DOM, styles, arbre d'accessibilité, réseau, captures d'écran ; preuves hachées | Choisit l'échantillon de pages | `capture` | F-MES-1 à 6, R4 |
| **Auditer** | Applique les contrôles des domaines demandés ; verdicts *Automatiques*, `review` pour les *Assistés* | — | `audit { url, domains[], audit_type }` | F-AUD-x, R1, R2 |
| **Évaluer** | Ordonne la file de revue ; calcule taux (domaines calibrés) ou maturité (autres) | Pose les décisions de revue, hors agent | `evaluate` (lecture seule), page de revue | F-VIS-8 à 10, R3, R5, R7 |
| **Recommander** | Relie verdicts et décisions aux leviers et aux offres du catalogue | Valide offres et prix | `recommend` | F-OPP-x, F-LEV-x, R8, R9, R13, ADR 0004 |
| **Remédier** | Propose un correctif localisé dans le code | Approuve ; livré en PR | `remediate`, `source_map` | F-REM-x, R6 |
| **Vérifier** | Re-capture et compare à l'audit de référence | Confirme | `verify` | F-REM-x |
| **Suivre** | Écarts dans le temps, veille réglementaire | Décide des relances | `watch` | F-VEI-x, F-CPT-x |
| **Rapporter** | Rapport, grille, déclaration, brief | Approuve avant envoi | `report`, `compte_brief` | F-PRV-x, F-COM-x, R10, R11 |

Les outils transverses restent : `list_criteria` / `list_controls`, `get_test_methodology`, `lint_static`, `compte_*`, `get_audit_result`, `list_audit_results`.

### 5.2 Les domaines de la famille Visibilité

| Domaine | Paramètre | Référentiel | Captures | Automatisation | État |
|---|---|---|---|---|---|
| Accessibilité | `a11y` | RGAA 4.1.2, EAA, WCAG 2.2 (mapping) | DOM, styles, AX, captures, IGT clavier | A / As / I | [code] existant, à assainir (§7) |
| Éco-conception | `eco` | RGESN [ouvert : périmètre et statut réglementaire, map Compte] | Réseau (I1), DOM | A / As | À construire : capture réseau d'abord |
| Performance structurelle | `perf` | Poids, requêtes, formats, cache, scripts bloquants | Réseau (I1) | A | À construire ; jamais de CWV (R14) |
| SEO technique et moteurs IA | `seo` | Statuts, redirections, liens cassés, données structurées, robots et `llms.txt` (lecture) | DOM, réseau, robots | A / As | À construire ; F-AUD-5/6 (robots) |

Identifiants qualifiés par référentiel (`rgaa:1.1.1`, `rgesn:…`) : prérequis de `eco` ([socle](socle-audits-metiers-agences-esn.md) A1, F-REF-1).

### 5.3 Les familles suivantes

Inchangées sur le fond, réordonnées après Visibilité : **Confiance** (traceurs et consentement, sécurité passive, délivrabilité, souveraineté), **Conversion et contenu** (UX, contenu, médias, design system), **Socle technique ESN** (stack, dépôt et SBOM, run). Le détail des domaines reste celui des [domaines cibles](domaines-cibles-et-ameliorations.md) §4.

---

## 6. Architecture

```
 Surfaces : Claude / Codex (MCP stdio) · extension navigateur (MCP HTTP) · CLI · TUI · API REST · page de revue
                                   │
 Plugins (orchestration seulement, DC-4)
   holo-socle ........ déclare le moteur (seul .mcp.json, U-4) ; diagnostic d'installation
   holo-a11y / eco / perf / seo ... skills et agents par domaine (aujourd'hui : rgaa-consultant, acces-accessibility, rgaa-codex)
   holo-compte ....... parcours agence par persona, catalogue, brief, veille (aujourd'hui : rgaa-compte)
                                   │ un moteur, outils = verbes du cycle, domaine en paramètre (U-1)
 ┌─────────────────────────────────┴──────────────────────────────────────────┐
 │ Moteur holo-mcp (Rust, aujourd'hui rgaa-mcp)                                 │
 │  Capture : Obscura (pool de navigateurs partagé) + collecteurs réseau/domaine│
 │  Contrôles par domaine, en données (F-REF-1) → bundle unique haché            │
 │  Garde-fous : fusion déterministe, R1–R14, contrôleur                         │
 │  Contrat de stockage (U-3) ─┬─ Mode Local : SQLite (~/.holo)                  │
 │                             └─ Mode Instance : API /v1 (clé, portées)         │
 └──────────────────────────────────────────────────────────────────────────────┘
                                   │ Mode Instance
 Instance de l'agence (OVHcloud UE, DC-9) : rgaa-api + Postgres (organisations, comptes clients,
 actifs, bundles, findings, checkpoints, versions, journaux) · passerelle LLM · page de revue
```

**Règles d'architecture**
1. Les agents orchestrent et rédigent ; le moteur mesure, rend les verdicts *Automatiques*, chiffre et contrôle.
2. Les outils exposés aux agents **n'écrivent ni statut, ni prix, ni validation** (R7, R9, R10).
3. **Un pool de navigateurs par moteur**, partagé par tous les outils ; il se relance s'il meurt (B1, B2).
4. Le Mode Instance n'utilise que les routes `/v1/…` authentifiées, jamais `/audit` (route historique, désormais derrière la même clé Bearer).
5. Un secret (clé LLM, clé d'instance) ne vit **que** dans le trousseau système ou un fichier `600` dédié, lu au démarrage (B7).

---

## 7. État réel et dette bloquante (débogage du 2026-12-04)

Mesuré sur `master` @ `333514b`, binaire `rgaa-mcp 0.1.0`, `obscura 0.2.4`, 12 CPU. Détail, reproductions et pistes : [rapport de débogage](../audits/bugs-rgaa-mcp-2026-12-04.md).

### 7.1 Ce qui fonctionne
`get_test_methodology`, `lint_static`, `list_analysis_plugins`, `run_analysis_plugin` (221 mesures de contraste sur ameli.fr), `analyze` sur un serveur neuf ; MCP HTTP en service systemd (`127.0.0.1:3917`, jeton obligatoire, proxy HTTPS `:3918`) ; clé Mistral valide et trois modèles disponibles (`mistral-large-4`, `zai-glm-5-3-flash`, `voxtral-mini-transcribe-3`).

### 7.2 Dette bloquante → jalon J-1

« Issue » = ticket GitHub existant ; **nouveau** = constat du débogage sans ticket (à créer, annexe A).

| ID | Gravité | Constat | Cause | Issue | Exigence |
|---|---|---|---|---|---|
| **B1** | Bloquant | Après un `analyze`, tout `audit_url` échoue : « worker budget exhausted » | `WorkerLease::acquire` donne tout le budget au premier pont ; l'orchestrateur ouvre un second pont | **nouveau** ; la contre-pression par `Semaphore` est déjà le contrat visé par [#38](https://github.com/jamon8888/Holo-RGAA/issues/38) | **F-ASN-1** |
| **B2** | Majeur | Un pool mort n'est jamais relancé (zombie, workers orphelins) | `LazyObscuraBridge.started` jamais remis à faux | **nouveau** ; voisin de [#244](https://github.com/jamon8888/Holo-RGAA/issues/244) A1 (orphelins au `Drop`, corrigé) et A2 (adoption d'un serveur étranger) | **F-ASN-2** |
| **B3** | Majeur | `get_audit_result` renvoie toujours `null` ; `audit_url` ne garde pas le détail par critère | `NoOpStorageService` dans les deux serveurs MCP | [#244](https://github.com/jamon8888/Holo-RGAA/issues/244) B1 ; dossier durable de l'epic [#562](https://github.com/jamon8888/Holo-RGAA/issues/562) | **F-ASN-3** |
| **B4** | Majeur | IGT clavier : « aucun élément interactif » sur une page pleine de liens | **Obscura en headless ne déplace pas le focus sur un Tab synthétique**, avec ou sans `code` et `vkey` (établi dans [#29](https://github.com/jamon8888/Holo-RGAA/issues/29), 0.2.0 et 0.2.2). Le moteur lit alors `null` comme une valeur et conclut à tort, au lieu de dire que le test n'a pas pu s'exécuter | [#29](https://github.com/jamon8888/Holo-RGAA/issues/29), [#264](https://github.com/jamon8888/Holo-RGAA/issues/264) | **F-ASN-4** |
| **B5** | Mineur | Message de licence de `source_map` qui nomme « remediation » | Porte de licence partagée | **nouveau** | **F-ASN-5** |
| **B6** | Mineur | Comptes non configurés signalés comme `INVALID_INPUT` | Mauvais code d'erreur | **nouveau** ; taxonomie d'erreurs de [#63](https://github.com/jamon8888/Holo-RGAA/issues/63) (architecture ancienne, cf. annexe A) | **F-ASN-5** |
| **B7** | Majeur (sécurité) | Clé LLM en clair dans `llm.env`, deux copies `.bak`, et des copies dans des caches d'outils | Pas de trousseau côté MCP | [#605](https://github.com/jamon8888/Holo-RGAA/issues/605) (clé lisible par d'autres) ; question tranchée côté navigateur en [#496](https://github.com/jamon8888/Holo-RGAA/issues/496) | **F-ASN-6** |
| **B8** | Majeur | Deux plugins installés lancent deux moteurs | `.mcp.json` dans `rgaa-consultant` **et** `rgaa-compte` | **nouveau** | **F-ASN-7** |
| **B9** | Bloquant (R9) | `compte_brief` affiche un prix, une offre et une validation fournis par le modèle | L'outil accepte des opportunités construites par l'appelant | [#613](https://github.com/jamon8888/Holo-RGAA/issues/613) (P0) | **F-ASN-9** |
| **B10** | Majeur | Avec `mistral-large-4`, 64 critères sur 106 perdent leur estimation (blocs `thinking`, budget de tokens, délai) | Format de réponse et paramètres de complétion. Le format est déjà lu dans `rgaa-agent/src/http.rs` sur `origin/master` ; paramètres et séparation restent ouverts | [#560](https://github.com/jamon8888/Holo-RGAA/issues/560), [#557](https://github.com/jamon8888/Holo-RGAA/issues/557), [#558](https://github.com/jamon8888/Holo-RGAA/issues/558) | **F-ASN-10** |
| **B11** | Majeur | `audit_url` n'a aucun délai maximal | — | [#244](https://github.com/jamon8888/Holo-RGAA/issues/244) A3 | **F-ASN-1** (même chantier que le pool) |
| **prd-04** | Majeur avant pilote | L'API écoute sur `0.0.0.0:3000` par défaut (`rgaa-api/src/main.rs`). **Corrigé depuis la carte prd-04 [code, `origin/master`]** : `/audit` et `/v1/batches` sont derrière `auth_middleware` (`rgaa-api/src/lib.rs`) et l'URL est validée par `validate_audit_url` (`routes.rs`) | Adresse d'écoute par défaut | Lot A2 (carte PRD unique), [#629](https://github.com/jamon8888/Holo-RGAA/issues/629) | **F-ASN-8** |

Note de configuration constatée : la configuration locale (`RGAA_LLM_TIMEOUT_SECS=240`, `RGAA_LLM_MAX_TOKENS=8192`, `RGAA_LLM_REASONING_EFFORT=medium`) contourne déjà deux des trois causes de B10 ; ces valeurs ne sont écrites nulle part dans la documentation d'installation.

---

## 8. Exigences fonctionnelles

Les exigences des deux PRD restent valables sous leurs identifiants. Celles-ci s'y ajoutent.

### 8.1 Assainissement (`F-ASN`) — jalon J-1

| ID | Exigence | Prio | Critère d'acceptation |
|---|---|---|---|
| F-ASN-1 | Un seul pool de navigateurs par moteur, partagé par `analyze`, `audit`, `run_analysis_plugin` et l'orchestrateur ; ou un bail partiel avec attente bornée | P0 | `analyze` puis `audit_url` dans la même session : les deux réussissent (reproduction JSON-RPC du rapport) |
| F-ASN-2 | Contrôle de vie du pool avant usage ; relance et restitution du bail ; aucun zombie | P0 | Test : tuer le pool, rappeler `analyze` → succès |
| F-ASN-3 | Contrat de stockage U-3 : `save_audit`, `get_audit`, `list_audits`, en Mode Local et en Mode Instance ; `audit` renvoie `stored` et `storage_error` | P0 | Un audit lancé par le MCP est relu par `get_audit_result` et accepté par `verify_fix` dans les deux modes |
| F-ASN-4 | IGT clavier honnête : si le focus ne bouge pas après un Tab, le résultat est « non exécutable sous Obscura » (jamais « aucun élément interactif ») ; preuve de déplacement du focus par le harnais de [#29](https://github.com/jamon8888/Holo-RGAA/issues/29), sinon bascule sur un Chrome admis par le registre | P0 | Page fixe à 3 liens : 3 éléments si le focus bouge, statut « non exécutable » sinon ; aucun faux « aucun élément » |
| F-ASN-5 | Messages d'erreur qui nomment l'outil, la `Feature` de licence ou les variables manquantes | P1 | Tests sur chaque message |
| F-ASN-6 | Secrets lus depuis le trousseau ou un fichier `600` unique ; aucun `.bak` créé par les outils ; procédure de rotation | P0 | Contrat : aucune clé dans les fichiers suivis ; doc d'installation |
| F-ASN-7 | Plugin socle unique déclarant le moteur ; les autres plugins en dépendent | P0 | Deux plugins installés → un seul processus moteur |
| F-ASN-9 | `compte_brief` ne prend que des références (`regle_id`, actif, empreintes) et résout offre, prix et validation depuis le catalogue de l'instance ([#613](https://github.com/jamon8888/Holo-RGAA/issues/613)) | P0 | Tout champ prix, offre ou validation fourni par l'appelant est refusé |
| F-ASN-10 | Mistral Large 4 rend une estimation pour chaque critère assisté : paramètres alignés, thinking séparé du verdict ([#557](https://github.com/jamon8888/Holo-RGAA/issues/557), [#558](https://github.com/jamon8888/Holo-RGAA/issues/558), [#560](https://github.com/jamon8888/Holo-RGAA/issues/560)) ; valeurs recommandées documentées dans l'installation | P0 | Reproduction de #560 : 106 critères estimés |
| F-ASN-8 | Lot A2, **reste** : écoute `127.0.0.1` par défaut (`LISTEN_ADDR` explicite pour exposer). L'authentification de `/audit` et `/v1/batches` et la validation d'URL sont déjà en place : les couvrir par des tests de route s'ils manquent | P1 | Test de l'adresse par défaut ; tests de route 401 et URL privée |

### 8.2 Cycle unifié (`F-CYC`)

| ID | Exigence | Prio | Critère d'acceptation |
|---|---|---|---|
| F-CYC-1 | Outils verbes du cycle avec paramètre `domains` ; un domaine non couvert par la licence est refusé avec la `Feature` manquante | P0 | Schéma MCP ; test de refus |
| F-CYC-2 | Une capture alimente tous les domaines demandés ; un bundle unique | P0 | Un audit `a11y`+`perf` = une seule visite par page |
| F-CYC-3 | Compatibilité : les outils actuels (`audit_url`, `analyze`, `verify_fix`…) restent comme alias pendant une version, marqués dépréciés | P1 | Les skills existants passent SkillEvaluator Tier 1 sans modification |
| F-CYC-4 | Domaines non calibrés : maturité et preuves, **pas de taux** | P0 | Garde-fou §7.2 des domaines cibles |

### 8.3 Domaines Visibilité (`F-VISD`, distinct de `F-VIS`, la page de revue du PRD Europe)

| ID | Exigence | Prio | Critère d'acceptation |
|---|---|---|---|
| F-VISD-1 | Capture réseau dans Obscura : requêtes, poids, en-têtes, types (I1). **En cours** : [#608](https://github.com/jamon8888/Holo-RGAA/issues/608), PR [#616](https://github.com/jamon8888/Holo-RGAA/pull/616) (journal dédupliqué, non branché aux audits ; Obscura 0.2.4 ne donne ni octets décodés ni en-têtes de requête) | P0 | Fixtures `rgaa-test-corpus` ; limites hc-01 et #616 documentées ; branchement à la capture d'audit (PR suivante) |
| F-VISD-2 | Domaine `perf` : poids, nombre de requêtes, formats d'image, cache, scripts bloquants ([#611](https://github.com/jamon8888/Holo-RGAA/issues/611), bloqué par #608) | P0 | Aucun libellé CWV dans les sorties (R14) ; seuils lus en données, validés par l'agence (à arbitrer dans #611) |
| F-VISD-3 | Identifiants qualifiés par référentiel (F-REF-1 ; [#609](https://github.com/jamon8888/Holo-RGAA/issues/609) : tranche 1 `QualifiedId` fusionnée en [#615](https://github.com/jamon8888/Holo-RGAA/pull/615), tranche 2 à faire), puis domaine `eco` sur le RGESN ([#612](https://github.com/jamon8888/Holo-RGAA/issues/612)), **après** confirmation du statut et du périmètre ([#610](https://github.com/jamon8888/Holo-RGAA/issues/610), humain) | P1 | Fixtures pass/fail par critère RGESN couvert ; aucun numéro de critère écrit de mémoire |
| F-VISD-4 | Domaine `seo` : statuts, redirections, liens cassés, données structurées, robots et lecture `llms.txt` (**aucune issue : à créer**, annexe A) | P1 | Fixtures ; aucun score de « visibilité IA » |
| F-VISD-5 | Rapport Visibilité unique, quatre domaines, avec pour chacun taux ou maturité selon F-CYC-4 | P1 | Rapport sur un compte doré |

### 8.4 Parcours agence (`F-PAR`)

| ID | Exigence | Prio | Critère d'acceptation |
|---|---|---|---|
| F-PAR-0 | **Dossier de mission** durable et versionné : client, périmètre autorisé, référentiel et moteur, échantillon justifié, matrice page × test, environnements, auteurs et relectures. C'est l'état que lit le parcours (epic [#562](https://github.com/jamon8888/Holo-RGAA/issues/562)) | P0 | Suspendre et reprendre un dossier sans l'historique de conversation |
| F-PAR-1 | `/holo-compte:onboarding` : demande le rôle, lit l'état du compte client dans l'instance, propose l'étape suivante du cycle qui revient à ce rôle, sinon dit à qui passer la main | P0 | Spec [onboarding](../superpowers/specs/2026-12-04-onboarding-parcours-agence-design.md) ; SkillEvaluator Tier 1 ≥ 70 |
| F-PAR-2 | Prérequis vérifiés au premier lancement : moteur, Obscura, LLM, licence, mode de stockage, instance | P0 | Chaque échec renvoie la procédure correspondante |
| F-PAR-3 | Le skill `catalogue` (ex-`onboarding` du plugin accessibilité) rejoint le plugin Compte | P0 | Plus aucune mention d'`onboarding` dans `rgaa-consultant` |
| F-PAR-4 | Lien natif audit ↔ compte client, porté par le dossier de mission (F-PAR-0), au lieu du rapprochement par URL | P1 | Migration Postgres ; `list_audits { compte_id }` |
| F-PAR-5 | Étapes Évaluer et Rapporter du parcours : tests humains et assistés guidés critère par critère ([#563](https://github.com/jamon8888/Holo-RGAA/issues/563)) ; dossier de sortie et publication avec validation humaine ([#565](https://github.com/jamon8888/Holo-RGAA/issues/565)) ; documents fournis tracés ([#564](https://github.com/jamon8888/Holo-RGAA/issues/564)) | P0 | Critères des epics |
| F-PAR-6 | Pilote du parcours avec les deux personas novices ([#566](https://github.com/jamon8888/Holo-RGAA/issues/566)) | P0 | Protocole et mesures de #566 |

---

## 9. Exigences non fonctionnelles

Celles des deux PRD, plus :
- **NF-U1** : un moteur = un pool de navigateurs ; consommation mémoire mesurée et documentée par nombre de workers.
- **NF-U2** : les schémas SQLite (Mode Local) et Postgres (Mode Instance) partagent le même modèle de bundle et de findings ; migration Local → Instance par import de bundles.
- **NF-U3** : toute réponse d'outil qui renvoie un identifiant garantit qu'il est relisible, ou dit pourquoi non (`stored: false`).

---

## 10. Offre

Inchangée sur la structure (hc-09) : paliers, unité = compte client suivi, Confort par défaut, Souveraine sur devis. Lecture avec U-2 et U-3 :
- **Palier gratuit** : Mode Local, plugin socle + plugin(s) de domaine, sans plugin Compte.
- **Paliers payants** : Mode Instance, plugin Compte, parcours agence, page de revue ; domaines ouverts par `Feature`.
- La famille Visibilité est la **première offre vendable** aux agences. [hypothèse] Prix après F-EVAL-3 (inchangé).

---

## 11. Indicateurs

Ceux des deux PRD, plus :
- Taux d'audits **relus avec succès** après enregistrement (cible : 100 %, NF-U3).
- Part des parcours `onboarding` menés jusqu'au rapport, par persona.
- Nombre de visites par audit multi-domaines (cible : une par page, F-CYC-2).

---

## 12. Jalons

| Jalon | Contenu | Porte de sortie |
|---|---|---|
| **J-1 Assainissement** (nouveau, U-5) | F-ASN-1 à 10 | Reproductions B1 à B4 du rapport en échec → en succès ; un seul moteur ; API non exposée par défaut |
| **Socle commun** (avant M1, PRD Compte) | Inchangé ([#572](https://github.com/jamon8888/Holo-RGAA/issues/572) ReviewEvent multi-cibles, [#573](https://github.com/jamon8888/Holo-RGAA/issues/573) approbation de livrable, [#574](https://github.com/jamon8888/Holo-RGAA/issues/574) instance OVHcloud, [#575](https://github.com/jamon8888/Holo-RGAA/issues/575) évaluation agentique) + F-ASN-3 (stockage) + F-PAR-0/1/2 sur l'accessibilité seule | Instance Confort opérationnelle ; parcours onboarding jusqu'au rapport sur un compte doré |
| **M1** (PRD Europe) | Inchangé (cabinets d'audit, D5, D9) | Inchangée |
| **J0 Visibilité** (remplace l'ouverture de J0a, U-2) | F-CYC-1/2, F-VISD-1/2 (#608 / PR #616, #611), F-PAR-3/4, socle Compte de J0a (portefeuille, catalogue, opportunités, contrôleur) | Un brief Visibilité (a11y + perf) prouvé et chiffré sur chaque compte doré |
| **J1** | F-VISD-3/4/5 (#609, #610, #612 ; SEO à créer) + J0b et J1 du PRD Compte | Inchangée (agences payantes, seuils d'évaluation) |
| **J2 Confiance** | Délivrabilité, sécurité passive, traceurs (glissés depuis J0a) + J2 ESN | Inchangée |
| **J3** | Inchangé | Inchangée |

Aucune date (C-3) : les jalons s'enchaînent par leurs portes ; prd-05 fixe le séquencement.

---

## 13. Risques

| Risque | Effet | Parade |
|---|---|---|
| U-1 casse les skills existants | Régression du pilote M1 | F-CYC-3 (alias une version), SkillEvaluator en CI |
| Le RGESN n'est pas un référentiel opposable (statut non confirmé) | Promesse de conformité intenable | Afficher une maturité, pas un taux (F-CYC-4) ; recherche dédiée |
| Glisser délivrabilité et sécurité passive retarde les ESN | J2 plus tard | Ces domaines n'ont pas besoin d'Obscura : ils peuvent avancer en parallèle si la capacité le permet (prd-05) |
| J-1 sous-estimé | Retard du socle commun | B1 à B4 ont des reproductions et des causes localisées (rapport §1-4) |
| Fuite de secrets par les outils de développement | Clé à faire tourner | F-ASN-6 ; rotation après le débogage du 2026-12-04 |

---

## 14. Questions ouvertes

Reprises sans changement : celles du PRD Europe §14 et du PRD Compte §14 ; tickets ouverts des cartes (prd-05, prd-06, prd-08 à prd-12 ; hc-10, hc-11, hc-12).

Nouvelles :
- **Q-U1** : nom des outils du cycle (`audit` ou `holo_audit`) et calendrier de dépréciation des alias.
- **Q-U2** : renommage des plugins (`holo-socle`, `holo-a11y`, `holo-compte`) avant ou après M1 ? (S-3 dit « après M1 » pour l'accessibilité.)
- **Q-U3** : périmètre RGESN du premier jalon (quels critères sont mesurables par capture).
- **Q-U4** : le Mode Local doit-il pouvoir pousser ses bundles vers une instance (montée en palier) dès J0 ?
- **Q-U5** : confirmation par prd-05 que la famille Visibilité passe avant délivrabilité et sécurité passive.

---

## Annexe A — Rapprochement avec le backlog GitHub (2026-12-04)

### A.1 Issues à créer (constats sans ticket)

| Titre proposé | Constat | Exigence |
|---|---|---|
| fix(obscura): un seul pool de navigateurs par moteur, partagé par l'orchestrateur | B1 (+ B11) | F-ASN-1 |
| fix(mcp): relancer un pool Obscura mort et rendre son bail | B2 | F-ASN-2 |
| feat(mcp): contrat de stockage Local / Instance ; `audit_url` enregistre et relit | B3 | F-ASN-3 |
| fix(igt): dire « non exécutable » quand le focus ne bouge pas | B4 (complète #29) | F-ASN-4 |
| fix(mcp): messages de licence et de configuration qui nomment l'outil et les variables | B5, B6 | F-ASN-5 |
| fix(plugins): un seul plugin déclare le moteur | B8 | F-ASN-7 |
| feat(seo): domaine SEO technique et lisibilité par les moteurs IA | F-VISD-4 | F-VISD-4 |
| feat(mcp): outils du cycle avec paramètre `domains` et alias dépréciés | U-1 | F-CYC-1 à 3 |

### A.2 Issues à requalifier

| Issues | Constat | Proposition |
|---|---|---|
| [#51](https://github.com/jamon8888/Holo-RGAA/issues/51) à [#64](https://github.com/jamon8888/Holo-RGAA/issues/64) (Edge Functions, WASM, widget, Oracle VM, `rgaa-server`) | Décrivent une architecture antérieure (Vercel, Oracle). Elle est remplacée par l'instance gérée OVHcloud (DC-9, [#574](https://github.com/jamon8888/Holo-RGAA/issues/574)) et le moteur MCP unique | Fermer en renvoyant vers ce PRD, ou réécrire celles qui gardent un sens (#51 schéma Postgres : déjà livré par `rgaa-storage` ; #63 taxonomie d'erreurs : à reprendre dans F-ASN-5) |
| [#62](https://github.com/jamon8888/Holo-RGAA/issues/62) (paliers Free/Pro 49 $) | Contredit hc-09 (paliers à l'unité « compte client suivi », montants après F-EVAL-3) | Fermer au profit de hc-09 et prd-10 |
| [#86](https://github.com/jamon8888/Holo-RGAA/issues/86), [#159](https://github.com/jamon8888/Holo-RGAA/issues/159) (« réparer rgaa-mcp-http ») | Constaté le 2026-12-04 : `rgaa-mcp-http` répond (`/health`, `tools/list` 18 outils, 401 sans jeton), en service systemd | Vérifier le SSE (`/mcp/events`), puis fermer |
| [#93](https://github.com/jamon8888/Holo-RGAA/issues/93), [#88](https://github.com/jamon8888/Holo-RGAA/issues/88), [#89](https://github.com/jamon8888/Holo-RGAA/issues/89), [#90](https://github.com/jamon8888/Holo-RGAA/issues/90) (mode MCP, `lint_static`, `verify_fix`, `source_map`) | Outils présents dans le serveur. Le 2026-12-04 : `lint_static` testé et fonctionnel, `source_map` refusé par la licence free (B5), `verify_fix` non testé faute d'audit relisible (B3) | Vérifier les critères d'acceptation après F-ASN-3, puis fermer |

### A.3 Travaux en cours qui servent directement ce PRD

| Travail | Exigence |
|---|---|
| PR [#616](https://github.com/jamon8888/Holo-RGAA/pull/616) capture réseau | F-VISD-1 |
| PR [#615](https://github.com/jamon8888/Holo-RGAA/pull/615) (fusionnée) identifiants qualifiés, tranche 1 | F-VISD-3 |
| PR #597 (fusionnée) paquet `.mcpb`, et [#568](https://github.com/jamon8888/Holo-RGAA/issues/568) | U-4 (le paquet Claude Desktop est le plugin socle de ce client) |
| PR #604, #606 (fusionnées) socle compte client, rétention | F-PAR-0, F-PAR-4 |
| PR #598, #600 (fusionnées) marque blanche, remise approuvée des livrables | F-PAR-5 |
| Epics [#562](https://github.com/jamon8888/Holo-RGAA/issues/562) à [#566](https://github.com/jamon8888/Holo-RGAA/issues/566) | F-PAR-0, F-PAR-5, F-PAR-6 |

## 15. Relation avec les autres documents

| Document | Statut après ce PRD |
|---|---|
| [PRD Europe](PRD-holo-rgaa-europe.md) | Reste la référence du socle d'audit et du pilote M1 |
| [PRD Holo Compte](PRD-holo-compte-agences-esn.md) | Reste la référence du Compte et des domaines ; §12 lu avec le §12 de ce document |
| [Domaines cibles](domaines-cibles-et-ameliorations.md) | Source de la famille Visibilité (V1) |
| [ADR 0007](../adr/0007-un-cycle-commun-le-domaine-en-parametre.md) | Décision U-1 |
| [Spec onboarding](../superpowers/specs/2026-12-04-onboarding-parcours-agence-design.md) | Mise en œuvre de F-PAR-1 à 3 et d'une partie de F-ASN-3 |
| [Rapport de débogage](../audits/bugs-rgaa-mcp-2026-12-04.md) | Source de §7 et de F-ASN |
| Cartes Wayfinder | Ce PRD alimente prd-12 (PRD unique) ; il ne la ferme pas |

## 16. Journal des révisions

| Version | Date | Changement |
|---|---|---|
| v1 brouillon | 2026-12-04 | Création : cycle commun, famille Visibilité, stockage unique, plugin socle, jalon J-1 tiré du débogage |
| v1.1 brouillon | 2026-12-04 | Rapprochement avec les issues et PR : B4 recausé d'après #29, constats B9 à B11 (#613, #560, #244), F-ASN-9/10, F-PAR-0/5/6 (epics #562 à #566), persona agent de service public, issues des domaines Visibilité (#608 à #612, PR #616), annexe A |
