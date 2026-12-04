# Socle d'audits métiers pour agences digitales et ESN — analyse et spécification

> Statut : proposition (2026-12-02). Base : le code de `rgaa-rs/` à HEAD `28cecac` (après #549, #556, #561), revérifiée via basemind le même jour.
> **En cas de désaccord, le code gagne.** Rien ici n'est implémenté.
> **Vocabulaire** : volet d'analyse antérieur aux termes de `GLOSSARY.md` (section « Comptes clients des agences »). Lire « constat » comme *verdict* (machine) ou *décision de revue* (humain), « compte » comme *compte client*. Le document normatif est le [PRD Holo Compte](PRD-holo-compte-agences-esn.md).

## 1. L'idée en une phrase

Réutiliser la chaîne **actif → preuve → constat → recommandation → opportunité chiffrée** que Holo-RGAA
fait déjà pour l'accessibilité, en remplaçant « le RGAA » par **un référentiel parmi d'autres**, et en ajoutant
la seule couche qui manque vraiment : **passer d'un constat technique à une piste de budget pour l'agence**.

```
Actifs client/prospect ─► Collecte ─► Plugins (preuves) ─► Fusion (constats) ─► Recommandations ─► Opportunités
  site, pages, repo,       spider,     rgaa-analysis        merge.rs             rgaa-remediation    NOUVEAU
  domaine, SIREN…          obscura     + sidecars                                (priorité, plan)     (offre × budget × timing)
```

## 2. Ce qui existe déjà et vaut de l'or (à garder tel quel)

| Invariant du socle | Où | Pourquoi c'est réutilisable |
|---|---|---|
| **Un plugin produit des preuves, jamais un verdict** (R-P1) | `rgaa-analysis/src/plugin.rs`, `types.rs` (`Preuve`, `Portee`, `Indice`) | C'est exactement ce qu'il faut pour un outil d'aide à la décision : on peut toujours remonter d'une reco à une mesure. |
| **Mesurée vs Estimée** (R-P2) | `Portee::{Mesuree, Estimee}` | Distingue « votre PHP 7.2 est EOL » (fait) de « votre tunnel convertit mal » (estimation). |
| **Fusion : le déterministe bat le LLM, le prudent gagne** | `rgaa-orchestrator/src/merge.rs` | Interdit qu'un LLM « invente » une opportunité contre une preuve. |
| **Niveaux Automatique / Assisté / Irréductible** | `GLOSSARY.md`, `automatable_criteres.json` | S'applique tel quel à n'importe quel critère métier (SEO, éco-conception, UX…). |
| **Référentiel en données, pas en code** | `rgaa-core/data/rgaa-4.1.2/*.json|toml`, `registry.rs` + invariants CI | Le patron pour ajouter un référentiel = ajouter un dossier de données + fixtures. |
| **Plugins hors processus (sidecar JSON-RPC stdio)** | `rgaa-analysis/src/sidecar.rs`, `examples/sidecar-*` | Les plugins métiers peuvent être écrits en Python/Node par l'agence elle-même. |
| **Remédiation : issue → proposition → approbation humaine → re-vérification** | `rgaa-remediation/{proposals,lifecycle,policy}.rs`, MCP `verify_fix` | Même cycle pour une reco métier : proposée, validée par un humain, mesurée ensuite. |
| **Priorité = impact revu × quick win, jamais l'avis machine** (R3) | `rgaa-remediation/src/priority.rs` | Règle à conserver pour le classement des opportunités. |
| **Historique et écarts** | `rgaa-remediation/src/baseline.rs` (`compare`) | Suivi de compte client dans le temps (« ce qui s'est dégradé depuis la dernière visite »). |
| **Comparaison inter-pages** | `rgaa-orchestrator/src/site_comparison.rs` | Compare les pages **d'un même site** (cohérence de navigation, thème 12). Ce n'est **pas** un benchmark entre sites : le comparatif client / concurrents est à construire (cf. §4.3). |
| **Garde de sortie réseau** | `rgaa-spider/src/egress.rs` (`forbidden_domain`, `is_forbidden_ip`) | Le crawler refuse les adresses privées et spéciales : indispensable dès qu'on audite des actifs de prospects. |
| **Citations versionnées** | `rgaa-core/src/citations.rs` (`Citation::Referentiel { test_id, referentiel_version }`, `Citation::Crawl`) | La notion de référentiel versionné existe déjà dans les citations : c'est l'amorce naturelle de A1/A2. |
| **Multi-tenant** (#549) | `rgaa-storage/migrations/003_tenancy.sql` (`org_id` sur audits, findings, clés…), `rgaa-api/src/routes.rs` | Une agence = une organisation ; ses clients et prospects vivent dans son périmètre. |
| **LLM multi-fournisseur, mode souverain / BYOK** | `rgaa-core/src/provider.rs` (`LlmMode`) ; palier gratuit + BYOK admis à l'audit complet (#556, `rgaa-cli/tests/license_gate.rs`) | Argument fort pour des agences/ESN qui manipulent des données client, et porte d'entrée gratuite du client desktop. |
| **MCP stdio + HTTP, licences par fonctionnalité** | `rgaa-mcp`, `rgaa-mcp-http`, `rgaa-license/src/tiers.rs` | Le canal de distribution vers un client desktop existe déjà. |
| **Plugin agent (skills, agents, commandes)** | `rgaa-rs/plugins/rgaa-consultant/` | Modèle direct des « plugins métiers ». |

## 3. Ce qui est spécifique au RGAA et doit être abstrait

Classé du plus structurant au plus cosmétique. Chaque ligne indique le point précis du code.

| # | Couplage RGAA actuel | Abstraction cible | Coût |
|---|---|---|---|
| A1 | Identifiants de tests nus (`"1.1.1"`) dans `AnalysisPlugin::tests()`, `Preuve.tests`, `Finding.criterion_id` | **Identifiant qualifié par référentiel** : `rgaa:1.1.1`, `rgesn:2.1`, `seo:title-unique`. Sans préfixe = `rgaa:` (compatibilité). | Moyen — touche core, analysis, rules, report |
| A2 | Un seul catalogue chargé par `include_str!` (`criteres.json`, `mechanisms.toml`) | **`Referentiel`** = un dossier de données (critères, tests, méthodologies, mécanismes, périmètres) chargé par id. RGAA devient la première instance. | Moyen |
| A3 | `AuditType::{Rapide, Complementaire, Complet}` (enum, ~36 usages dont l'API) | **Périmètre déclaré dans les données du référentiel** (`audit_types.json` porte déjà les listes ; l'enum reste comme vue RGAA, un périmètre générique s'ajoute à côté). | Faible à moyen |
| A4 | `CriterionStatus` (Pass, Fail, NeedsReview, NotApplicable, Error, NotTested) + `rgaa_report::compliance_rate` | Garder le statut pour les référentiels **de conformité** ; ajouter une **échelle de maturité** (0–4) pour les référentiels **d'évaluation** (UX, data, DevOps). Le référentiel déclare laquelle il utilise. | Moyen |
| A5 | `PageCapture` = une page web rendue (DOM, AX tree, capture, `ResourceFetcher`) ; **règle R-P3 : un plugin ne fait jamais d'appel réseau lui-même** | **`Actif`** : `Site`, `Page`, `Domaine` (DNS/TLS/mail), `Depot` (code source, cf. `rgaa-linter`), `Organisation` (SIREN, données publiques), `App` (stores). Chaque type d'actif a **son collecteur côté orchestrateur** (comme Obscura pour la page) ; les plugins lisent la capture, ils ne vont pas chercher. R-P3 est conservée telle quelle. | Élevé — c'est le vrai élargissement |
| A6 | `AuditPhase` figé (Axe, GapFix, PageContext, Agent…) | Phases = moteurs déclarés par le référentiel (`engine_plan.json` est déjà le bon patron). | Moyen |
| A7 | `from_finding` préfixe `"RGAA-"` ; adaptateurs React/Vue/Angular orientés correctif DOM | `RemediationIssue.criteria` qualifié (A1) ; les adaptateurs restent des **adaptateurs de correctif code**, propres aux référentiels techniques. | Faible |
| A8 | `Feature` de licence (`FullAudit`, `Remediation`, `Igt`…) | Une `Feature` par **référentiel** + par **couche décision** (`Opportunites`, `Portefeuille`). | Faible |
| A9 | Rapports = déclaration d'accessibilité, grilles, 12 pays (`rgaa-report`) | Le livrable réglementaire reste propre au RGAA ; ajouter un **livrable générique** « diagnostic + feuille de route chiffrée ». | Moyen |

**Ce qu'il ne faut pas abstraire** : les noms de crates (`rgaa-*`, renommer coûterait cher pour zéro valeur
client), Obscura, axe, la déclaration d'accessibilité, les 12 pays. Ils restent le référentiel n°1.

## 4. La couche qui manque : de la recommandation à l'opportunité

Aujourd'hui la chaîne s'arrête à `RemediationIssue` / `PatchProposal` (« voici le correctif »). Une agence ou une
ESN a besoin de la marche suivante : **« voici une mission vendable, son budget probable et pourquoi maintenant »**.

### 4.1 Modèle de données (nouveau, dans un crate `rgaa-opportunites`)

```
Constat      (existant : CriterionResult / Finding, qualifié par référentiel)
   │ n..1
Besoin       ex. « mise en conformité EAA du tunnel de commande »
   │         règles en données : constat(s) → besoin  (comme mechanisms.toml)
   │ n..1
Offre        catalogue PROPRE À L'AGENCE : prestation, unité (jours, forfait), TJM / prix, pré-requis
   │
Opportunité  = Besoin × Offre × Actif × Moteur d'urgence
             champs : fourchette budget (min–max, issue du catalogue, JAMAIS du LLM),
                      effort, levier (obligation légale | risque | gain | dette),
                      échéance (date légale, EOL, saisonnalité), preuves citées,
                      état (proposée → qualifiée → présentée → gagnée/perdue)
```

### 4.2 Règles non négociables (héritées du socle)

1. **Pas d'opportunité sans preuve** : chaque opportunité référence au moins un constat qui référence une `Preuve`
   (même règle que « une évaluation en erreur n'est pas une preuve »).
2. **Le chiffrage vient du catalogue de l'agence**, le LLM ne fait que rédiger et regrouper.
3. **Classement = impact revu par un humain** (R3 de `priority.rs`) ; l'estimation machine est affichée, jamais
   utilisée pour trier.
4. **Leviers datés** : une obligation légale porte sa source et sa date (ex. EAA en vigueur depuis le 28 juin 2025,
   loi REEN / RGESN, NIS2, recommandations CNIL cookies) — même discipline que `citations.rs`.
5. **Cycle de vie** calqué sur `lifecycle.rs` / `ApprovalState` : rien ne sort vers un client sans validation.

### 4.3 Moteur d'urgence (« pourquoi maintenant »)

Signaux à faible coût. Respect de R-P3 : un **collecteur** récupère la donnée (API publique, DNS), un plugin en tire une `Preuve` sur l'actif `Organisation` ou `Domaine` :
échéance légale applicable (secteur, taille), composant en fin de vie (CMS, framework, langage), dégradation depuis
la dernière mesure (`baseline.rs`), écart avec les concurrents (**nouveau** : même référentiel exécuté sur plusieurs sites puis comparé ; `site_comparison.rs` ne compare que les pages d'un site), signaux publics (appels
d'offres publiés, recrutements tech, changements juridiques de l'entreprise). Les signaux publics passent par des
API officielles, pas par du scraping de plateformes qui l'interdisent.

## 5. Référentiels métiers candidats (par ordre de rendement)

> Analyse approfondie (capacités, 13 améliorations, 17 domaines, feuille de route en vagues) :
> [domaines-cibles-et-ameliorations.md](domaines-cibles-et-ameliorations.md).

| Référentiel | Nature | Réutilise | Opportunité typique | Cible |
|---|---|---|---|---|
| **Accessibilité RGAA / EAA** | conformité | tout l'existant | mise en conformité, déclaration, formation | agence + ESN |
| **Éco-conception RGESN** | conformité (référentiel public structuré en critères, comme le RGAA) | catalogue, registre, sondes JS ; poids et requêtes **à capturer** (voir note) | refonte sobre, déclaration d'éco-conception | agence |
| **Performance (Core Web Vitals)** | mesure | Obscura, `Portee::Mesuree` | optimisation front, CDN, migration | agence |
| **SEO technique** | mesure + assisté | spider, sondes JS, `rgaa-analysis-text`, `layout` (titres) | refonte SEO, migration sans perte | agence |
| **Consentement & traceurs (RGPD)** | conformité | Obscura + **capture réseau à ajouter** (requêtes avant consentement) | CMP, plan de taggage, server-side | agence |
| **Stack & dette technique** | mesure | `rgaa-linter` pour les dépôts ; `adapters.rs::detect_framework` ne lit que du **code source** (React/Next/Vue/Angular) — la détection sur un site en ligne est une sonde JS à écrire | **migration / refonte / TMA** — le plus gros ticket ESN | ESN |
| **Surface de sécurité passive** | mesure | **collecteur `Domaine` à écrire** (en-têtes, TLS) — Obscura ne les remonte pas aujourd'hui | audit sécurité, mise à niveau, NIS2 | ESN |
| **Maturité data / martech** | maturité 0–4 | détection de tags | CDP, analytics, dashboards | agence |
| **UX / conversion** | maturité, assisté | agent LLM + captures ; `rgaa-explore` donne des **indices d'exploration** (outil de dev, sans valeur de preuve, à reproduire via `ObscuraBridge`) | refonte de tunnel, tests utilisateurs | agence |

**Note capture réseau** : `rgaa-obscura` n'active aujourd'hui le domaine CDP `Network` que pour poser des cookies (`apply_cookies`) ; il ne journalise ni requêtes ni en-têtes de réponse. Trois référentiels (RGESN, traceurs, sécurité passive) en dépendent : c'est **une brique commune à ajouter une fois**, à prouver sous Obscura (règle du registre : Chrome seulement sur preuve d'échec).

  **Vérifié le 2026-12-02 sur Obscura 0.2.4** (`obscura serve`, CDP, page locale avec CSS, JS, image et `fetch()`) :
  `Network.enable` est accepté et émet `requestWillBeSent`, `responseReceived` (`type`, `status`, en-têtes de
  réponse) et `loadingFinished` (`encodedDataLength`) pour **toutes** les ressources, `fetch()` compris. Limites
  observées : chaque événement arrive **en double** (dédupliquer par `requestId`) ; les **en-têtes de requête sont
  vides** ; `encodedDataLength` est la taille **décompressée**, pas la taille transférée sur le réseau, et
  `content-encoding` n'est pas exposé. Il doit donc alimenter `decoded_bytes` ; `transferred_bytes` reste inconnu.
  `performance.getEntriesByType("resource")` renvoie `[]`, donc **une sonde JS ne peut pas mesurer le poids**
  — la capture doit se faire côté CDP dans `rgaa-obscura`. Non vérifié : ressources tierces en HTTPS et détails TLS
  (`securityDetails`).

  Le test navigateur `rgaa-obscura/tests/network_capture.rs` reprend ce cas sur le corpus local : document,
  CSS, JS, SVG et `fetch()` donnent cinq requêtes distinctes, avec statut, type, octets décompressés et les en-têtes
  de réponse `content-type`, `content-length` et `cache-control` lorsqu'ils existent. Le sous-appel vers
  `127.0.0.2:9` est refusé par le prédicat injecté et absent du journal ; sans prédicat, la capture rend une liste
  vide. Une réponse SVG `max-age=3600` réutilisée lors d'une seconde navigation locale n'émet ni
  `Network.requestServedFromCache` ni `response.fromDiskCache` sous Obscura 0.2.4 ; le test compte les accès du
  serveur local pour établir que le corps n'est téléchargé qu'une fois. Les IDs
  des documents changent d'une navigation à l'autre : le test compare la liste stable par URL, statut, type et poids,
  puis vérifie séparément l'unicité des `requestId` au sein d'une capture. Le marqueur « tiers » compare les hôtes
  littéraux au document final ; la classification par site enregistrable reste à faire avant un usage métier.
  Une redirection locale `127.0.0.1` → `127.0.0.2` confirme que les ressources du document final ne sont pas
  classées tierces. Sur une navigation locale dont le serveur retarde la réponse de 31 s, Obscura 0.2.4 n'émet
  aucun événement `Network` avant l'échéance globale de 30 s. La capture conserve alors l'entrée `Document` avec
  `status: None`, en utilisant l'identifiant de commande `Page.navigate` comme repli ; pour les requêtes dont
  `requestWillBeSent` est émis, elle attend `loadingFinished` ou `loadingFailed` avant de terminer.

Recommandation : **RGESN en deuxième**. C'est le plus proche structurellement du RGAA (critères numérotés,
référentiel public français, même cible), donc le test le moins cher de l'abstraction A1–A3. Commencer par ses
critères qui ne demandent **pas** la capture réseau ; ajouter celle-ci en étape dédiée.

## 6. Distribution : client desktop + MCP + plugins métiers

### 6.1 Découpage MCP (par métier, pas par moteur)

| Serveur MCP | Outils (exemples) | Base existante |
|---|---|---|
| `audit` | `list_referentiels`, `audit_actif(referentiel, actif, perimetre)`, `get_audit_result`, `list_analysis_plugins`, `run_analysis_plugin` | `rgaa-mcp` (généraliser `audit_url`, `list_criteria`) |
| `portefeuille` | `list_comptes`, `add_actif`, `historique(actif)`, `ecarts_depuis(date)`, `comparer(actifs)` | `rgaa-storage`, `baseline.rs`, `site_comparison.rs` |
| `opportunites` | `detecter(compte)`, `chiffrer(opportunite)`, `qualifier`, `feuille_de_route(compte, horizon)` | nouveau crate (§4) |
| `catalogue` | `list_offres`, `importer_catalogue(csv)`, `tjm` | nouveau, simple (fichier TOML/CSV de l'agence) |
| `veille` | `signaux(organisation)`, `echeances(secteur)` | nouveau ; sidecars |

Une agence peut **brancher ses propres sidecars** (déjà supporté via `$RGAA_PLUGINS_DIR` et `sidecar.toml`) : c'est le
« plugin métier » côté moteur. Côté agent, un plugin métier = skills + agents + commandes comme
`plugins/rgaa-consultant/` (ex. `/diagnostic-compte`, `/preparer-rdv`, `/feuille-de-route`).

### 6.2 Client desktop — recommandation en deux temps

1. **D'abord, ne pas écrire de client** : livrer les serveurs MCP en bundles installables dans un client agent
   desktop existant (Claude Desktop, ou tout client MCP), plus le plugin métier (skills/commandes). Le moteur tourne
   en local (argument souveraineté déjà présent, `LlmMode` souverain / BYOK). Coût : packaging seulement.
2. **Ensuite, si les utilisateurs réclament des tableaux de bord** : une coquille **Tauri** (Rust, même workspace)
   qui embarque `rgaa-api` / `rgaa-mcp-http` en local et affiche portefeuille, opportunités et rapports. `rgaa-tui`
   prouve déjà que le moteur se pilote depuis un client local avec trousseau (`keyring.rs`) et licence.

## 7. Plan d'implémentation (règle de deux : on n'abstrait qu'après le 2e cas réel)

| Étape | Contenu | Critère de sortie |
|---|---|---|
| 0 | Glossaire : *Référentiel, Actif, Constat, Besoin, Offre, Opportunité, Levier* dans `GLOSSARY.md` ; ADR « identifiants qualifiés » | ADR acceptée |
| 1 | A1 + A2 + A3 : identifiants qualifiés (`rgaa:` par défaut), chargement de référentiel par id, périmètres en données | Tous les tests RGAA passent inchangés ; un référentiel factice à 3 critères s'audite |
| 2 | Capture réseau dans `rgaa-obscura` (requêtes, poids, en-têtes) puis **RGESN** comme 2e référentiel, avec ses fixtures dans `rgaa-test-corpus` et les invariants de `registry.rs` | Un audit RGESN complet sur le corpus local en CI |
| 3 | Couche opportunités (§4) en données + crate + MCP `opportunites` / `catalogue` | Sur 1 compte réel : opportunités toutes reliées à une preuve, chiffrage = catalogue |
| 4 | A5 (`Actif` au-delà de la page) : `Domaine` puis `Depot` (réutilise `rgaa-linter`) → référentiel « stack & dette » | Détection EOL sur un dépôt et un domaine |
| 5 | MCP `portefeuille`, packaging desktop, plugin métier agence | Démo « préparer un rendez-vous client » de bout en bout |
| 6 | A4 (échelle de maturité), référentiels assistés (UX, data) | Seulement si les étapes 2–5 sont utilisées |

## 8. Risques à traiter dès la conception

- **Légal — audit de prospects** : sur un actif non client, **observation passive uniquement** (ce qu'un navigateur
  voit ; `respect_robots` dans `AuditConfig` et la garde `rgaa-spider/src/egress.rs` existent déjà). Aucun test de sécurité actif sans mandat écrit : accéder
  ou tenter d'accéder à un système sans autorisation est pénalement sanctionné (art. 323-1 du code pénal).
- **RGPD — données de prospection** : les fiches organisation/contacts relèvent de la prospection B2B ; durée de
  conservation et information des personnes à prévoir dans `rgaa-storage`. L'isolation par organisation (`org_id`,
  #549) existe ; la purge et la durée de conservation non.
- **Crédibilité** : un chiffrage halluciné détruit la confiance d'un commercial en un rendez-vous. D'où §4.2 (2).
- **Dilution** : l'actif différenciant reste l'accessibilité vérifiée. Chaque nouveau référentiel doit tenir les
  mêmes invariants (fixtures pass/fail, niveaux d'automatisation, preuves) ou ne pas être livré.
