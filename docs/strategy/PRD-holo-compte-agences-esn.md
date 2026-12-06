# PRD — Holo Compte : une équipe d'agents de compte pour agences digitales et ESN

| | |
|---|---|
| **Statut** | **v1.9** (2026-12-03). Décisions arrêtées : DC-1 à DC-12 (grilling hc-06, §0), capacité C-1 à C-6 (hc-08, §0.1), revue V-1 à V-6 (hc-07, §0.2), **suite de plugins S-1 à S-6** (§0.3, [ADR 0005](../adr/0005-un-moteur-des-plugins-de-domaine.md), [ADR 0006](../adr/0006-skillevaluator-evalue-les-plugins.md)), **offre O-1 à O-9** (hc-09, §0.4) ; ADR 0004 **acceptée**. Points juridiques sous réserve du juriste (hc-10). Suivi : [carte wayfinder](../wayfinder/map-holo-compte.md). |
| **Portée** | Produit, offre, exigences fonctionnelles et non fonctionnelles, jalons, pour étendre Holo-RGAA aux métiers des agences digitales et des ESN petites et moyennes. |
| **Entrées** | Code `rgaa-rs/` à HEAD `28cecac` (vérifié le 2026-12-02) · [PRD Holo-RGAA Europe](PRD-holo-rgaa-europe.md) (v3) · [ADR 0004](../adr/0004-le-modele-ne-chiffre-pas-les-opportunites.md) · volets [socle](socle-audits-metiers-agences-esn.md), [domaines](domaines-cibles-et-ameliorations.md), [étude de marché](etude-existant-offres-agences-esn.md), [métiers](recommandations-metiers-agences.md), [plan d'action v2](plan-action-concret.md). |
| **Relation au PRD Europe** | **Extension, pas remplacement.** Holo Compte réutilise le moteur, les règles R1–R7 et les décisions D1–D9 ; il ne modifie pas le pilote M1 (D5 : cabinets d'audit RGAA). §15 détaille les points de contact et les tensions. |
| **Nom** | Suite : **Annalysa** (O-5) ; plugins *Annalysa Accessibilité*, *Annalysa Délivrabilité*…, *Annalysa Compte*. « Holo Compte » reste le nom de travail dans les fichiers jusqu'à la recherche d'antériorité (hc-12). |
| **Vocabulaire** | `GLOSSARY.md`, notamment la section « Comptes clients des agences » (§17). |

Convention de preuve (identique au PRD Europe) : **[code]** constaté dans le repo · **[mesure]** mesuré ·
**[recherche]** source externe citée dans les volets · **[hypothèse]** à valider · **[ouvert]** sans réponse.

---

## 0. Décisions arrêtées (grilling hc-06, 2026-12-02)

| ID | Décision | Raison |
|---|---|---|
| **DC-1** | Holo est une **suite de plugins MCP métiers, un par domaine**, posée sur un moteur de preuves commun ; chaque plugin de domaine sert seul. Le **plugin Compte** orchestre les plugins installés et en tire le livrable central, le **brief de compte** (état prouvé + opportunités chiffrées). **Repli** : si la porte de J0b échoue (DC-7), le plugin Compte se réduit à la veille (maintenance prouvée revendue par l'agence) ; les plugins de domaine restent. | **[hypothèse]** les agences achètent du pipeline et de la marge plutôt que des audits (étude §2) ; la porte de J0b la teste. Une suite s'adopte domaine par domaine. |
| **DC-2** | **Point d'entrée commercial : la maintenance prouvée** sur les contrôles *Automatiques*, sur les **comptes clients existants** de l'agence : **délivrabilité, sécurité passive et robots IA à J0b**, obsolescence à J1 (hc-08). L'EAA entre dans le brief **après la levée de D9** (#439, #371, #428, #429 ouverts au 2026-12-02) ; c'est un levier parmi d'autres, pas la porte d'entrée. | Ces contrôles sont mesurables sans Obscura (collecteur Domaine) ; l'obsolescence fondée sur Obscura est incomplète (hc-01) ; D9 interdit de montrer de l'accessibilité avant ses corrections ; la sanction EAA est une contravention de 5e classe (hc-04). |
| **DC-3** | Chaque domaine démarre **au niveau le plus haut que la preuve permet** : *Automatique* quand la mesure est déterministe (F-AUD-2/3/4/6), *Assisté* seulement pour les domaines de jugement (assistants IA, bannière, contenu, UX), durcis ensuite par fixtures. | Briefs propres dès le départ là où c'est possible ; reprend les niveaux du `GLOSSARY.md`. |
| **DC-4** | **Toute logique métier vit dans le moteur (MCP / CLI / API)**, jamais dans les skills : chiffrage, règles d'opportunités, contrôles de preuve compris. | F-PLG-4 du PRD Europe ; [ADR 0004](../adr/0004-le-modele-ne-chiffre-pas-les-opportunites.md) (acceptée). |
| **DC-5** | **Les prix viennent exclusivement du catalogue validé de l'agence.** Le modèle rédige, il ne chiffre pas. Il peut **proposer en interne** des règles ou des offres manquantes, actives seulement une fois validées par l'agence et testées. | Un chiffre inventé détruit la crédibilité de l'agence ; ADR 0004. |
| **DC-6** | **Prospect = observation passive** au sens de R12 (ce que fait un visiteur anonyme, clic sur la bannière de consentement compris) ; **compte client = mandat écrit** pour toute action active. Un mandat ne couvre jamais les systèmes d'un tiers. | Art. 323-1 du code pénal et RGPD ; sans le clic de consentement, F-AUD-7 perd la moitié de sa valeur. À confirmer par le juriste (hc-10). |
| **DC-7** | **Validation par l'usage en deux temps** : J0a sur comptes dorés seulement ; J0b avec 3 à 5 agences partenaires sous mandat signé (hc-10). **Porte** : une agence « réutilise » un brief quand elle l'a **présenté ou envoyé à un compte client réel** (déclaré, envoi passé par F-CTL-3) ; mesure **6 semaines** après l'équipement ; **moins de 2 agences sur 5 → arrêt et repli de DC-1**. Les devis (O2) sont mesurés, pas une porte. | Rythme d'un produit IA, sans exposer de vrais comptes clients avant les garde-fous et le cadre juridique. |
| **DC-8** | **Segment 1 : agences web / e-commerce de 3 à 30 personnes. Segment 2 : ESN de 50 à 500 personnes, à J2, si au moins une ESN demande un plan de compte.** | Douleur la plus directe ; l'argument ESN est réduit (CRA hors champ pour sites et SaaS, hc-04). |
| **DC-9** | **Instance gérée par agence** (offre Confort : OVHcloud, région UE, exploitée par Holo) en J0a et J0b. **Auto-hébergement** (API + Postgres chez l'agence) réservé à l'offre Souveraine. Seule exception : le **palier gratuit** (O-6) fait tourner le moteur sur le poste, en audit ponctuel, **sans portefeuille ni Postgres** (le moteur MCP local existe déjà) ; un portefeuille sans serveur n'est étudié qu'à J3, sur demande. | Postgres chez une agence de 3 personnes contredit F-DIST-3 ; NF-1 du PRD Europe prévoit déjà l'instance UE OVHcloud pour Confort. |
| **DC-10** | **Collectes** : pages publiques collectées et veillées **sur l'instance UE** (passif, R12) ; tout ce qui demande un mandat (parcours connecté, dépôt, connecteur) s'exécute **sur le poste de l'agence**, seuls les résultats hachés remontent. Jamais de page authentifiée vers une API externe. | Conséquence de DC-9 : la veille nocturne passe par les lots de `rgaa-api`. |
| **DC-11** | **IA** : clé de l'agence (BYOK) par défaut en J0a / J0b ; passerelle `managed` (Mistral UE, crédits) en option à J1, une fois le coût par compte client mesuré. | Marge inconnue tant que le coût n'est pas mesuré. |
| **DC-12** | **Données** : Holo est **sous-traitant** de l'agence (DPA, F-CPT-5) et, pour un compte client, **sous-traitant ultérieur** autorisé par une clause du mandat (art. 28 § 2 RGPD). Conservation : bundles pendant le suivi + 12 mois ; prospects purgés à 12 mois sans passage en client ; captures d'écran et DOM complets des **deux derniers passages** seulement, les plus anciens réduits aux preuves hachées et aux verdicts. | Les écarts exigent l'historique ; minimisation pour le reste. À valider par le juriste (hc-10). |

### 0.1 Capacité et séquencement (grilling hc-08, 2026-12-02)

| ID | Décision |
|---|---|
| **C-1** | **Avant le lancement du pilote M1**, Holo Compte ne mobilise de capacité que sur le **socle commun** (C-2). Tout ce qui lui est propre (opportunités, catalogue, auditeurs hors RGAA) démarre une fois M1 lancé. D5 reste prioritaire. |
| **C-2** | **Socle commun** (utile au pilote Europe, réalisable avant M1) : **F-INFRA-1** (l'instance gérée est l'instance Confort) ; le **modèle de données de F-CTL-3** (la page de revue de M1, F-VIS-8/9, accepte dès sa conception une décision sur un test RGAA, un contrôle ou un livrable, avec compte personnel) ; le **lanceur d'évaluation agentique** et **F-EVAL-2** (aucun harnais agentique n'existe, utile aussi à P-09). Hors socle commun : F-MES-1 (inutile au RGAA 4.1.2) et F-REF-1 (refonte du cœur trop risquée avant un pilote). |
| **C-3** | **Aucune date** pour J0a et J0b : ils commencent après le lancement de M1, selon le séquencement de prd-05 (carte PRD unique v3.1). |
| **C-4** | Ajout de **F-INFRA-1** en P0 (§9.13). |
| **C-5** | **J0a allégé** : F-MES-1, F-CAR-3 et F-AUD-4 passent à J1 ; DC-2 ajustée. |
| **C-6** | **Aucun recrutement avant la porte de J0b** (DC-7). Si elle est franchie, Holo Compte entre dans le scénario de financement (prd-11) avec une capacité dédiée ; sinon repli de DC-1 sans coût fixe engagé. |

### 0.2 Revue des contrôles et approbation des livrables (grilling hc-07, 2026-12-02)

| ID | Décision |
|---|---|
| **V-1** | **Une seule page de revue** (celle du pilote M1, F-VIS-8/9) avec **trois files** : tests RGAA, contrôles, livrables ; chacune triée par priorité ; authentification, raccourcis et vue détail communs. |
| **V-2** | **Tout membre authentifié de l'agence est relecteur**, y compris de ce qu'il a préparé ; le contrôle croisé (quatre yeux) est un réglage par agence à partir de J1. |
| **V-3** | La validation d'un livrable est une **approbation** (`GLOSSARY.md`) : `approuvé` ou `refusé` avec motif, sur un livrable identifié par son empreinte ; distincte de la décision de revue. |
| **V-4** | **Report** d'une décision de revue au passage suivant si l'empreinte de la preuve **et** la version du contrôle ou du référentiel sont inchangées ; auteur et date d'origine conservés, affichés « revue le … » ; toute autre situation rouvre la revue. Jamais de report d'une approbation. |
| **V-5** | **Impact métier** (`GLOSSARY.md`) sur les contrôles, **impact utilisateur** sur les tests RGAA ; posés par le relecteur. |
| **V-6** | **Même signature** (clé inaccessible à l'agent + hook `PreToolUse`, décision de la carte PRD unique) pour les décisions sur tests, sur contrôles et pour les approbations. |

### 0.3 Suite de plugins de domaine (2026-12-02)

| ID | Décision |
|---|---|
| **S-1** | **Un plugin de domaine par domaine métier** (accessibilité, délivrabilité, sécurité passive, obsolescence, assistants IA, lisibilité moteurs IA, traceurs et consentement, performance et éco-conception, design system, vidéo, dépôt et SBOM), plus un **plugin Compte** (portefeuille, catalogue, opportunités, brief de compte, veille) qui s'appuie sur les plugins installés. Chaque plugin de domaine est utilisable seul (audit ponctuel sans compte client). |
| **S-2** | **Un seul moteur MCP** (`rgaa-mcp`, futur `holo-mcp`) dont les outils sont **regroupés par domaine** (`a11y.*`, `deliv.*`, `secu.*`, `compte.*`…) ; un groupe s'active quand son plugin est installé et que la licence le couvre. Le plugin de domaine apporte skills, agents, commandes et l'activation de son groupe ; jamais de logique métier (DC-4). Voir [ADR 0005](../adr/0005-un-moteur-des-plugins-de-domaine.md). État Compte : première tranche livrée (liste/lecture, création prospect, actifs, import et brief déterministe sur entrées structurées) ; les passages et constats ne sont pas encore raccordés aux bundles d'audit, et l'activation par licence reste à faire. |
| **S-3** | Les plugins d'accessibilité existants (`rgaa-consultant`, `acces-accessibility`, `rgaa-codex`) sont **le premier plugin de domaine**, inscrits sous leur nom actuel ; harmonisation (nom, groupe `a11y.*`) **après le lancement de M1** (D5). |
| **S-4** | **La feuille de route s'exprime en plugins livrés par jalon** (§12) ; les exigences F-AUD-x détaillent chaque plugin. |
| **S-5** | **Une `Feature` de licence par plugin de domaine** (F-DIST-4) ; la grille commerciale (au plugin, en suite, en paliers) est décidée en hc-09. |
| **S-6** | **Chaque plugin de la suite est évalué par [NVIDIA SkillEvaluator](https://github.com/NVIDIA/SkillEvaluator)** (F-EVAL-5 à 7, [ADR 0006](../adr/0006-skillevaluator-evalue-les-plugins.md)) ; les sorties du moteur restent évaluées par les comptes dorés (F-EVAL-1 à 4). |

### 0.4 Offre, prix et nom (grilling hc-09, 2026-12-02)

| ID | Décision |
|---|---|
| **O-1** | Vente **en paliers** ; tous les plugins de domaine inclus, plugin Compte inclus dès le palier Agence. Unité de prix : **l'agence et ses comptes clients suivis** (ni par site, ni par plugin). La `Feature` par plugin (S-5) sert l'activation, pas la vente. |
| **O-2** | La **structure** de la grille est arrêtée ; les **montants** se décident après la mesure F-EVAL-3 (J0a) et se testent auprès des agences partenaires à la porte de J0b. Les fourchettes de §8.1 restent des hypothèses ; aucun montant arrêté n'entre dans ce dépôt public sans accord du porteur. |
| **O-3** | **Confort** (instance gérée, DC-9) est l'offre de tous les paliers payants ; **Souveraine** est une option sur devis ajoutée au palier. |
| **O-4** | Pas de grille ESN avant J2 ; contrainte posée : même unité (comptes clients suivis), même suite. |
| **O-5** | Nom de la suite : **Annalysa** ; plugins *Annalysa <Domaine>* et *Annalysa Compte*. Recherche d'antériorité INPI / EUIPO avant tout usage public (hc-12). |
| **O-6** | **Palier gratuit** : tous les plugins de domaine en **audit ponctuel**, moteur **local** (`.mcpb` ou CLI, hc-03), BYOK ; ni instance gérée, ni plugin Compte, ni marque blanche ; rapports marqués Annalysa ; collecte locale ; aucune télémétrie (NF-3). |
| **O-7** | **Compte client suivi** (`GLOSSARY.md`) : compte client, prospect ou mandat, ayant eu au moins un passage dans le mois calendaire. Le plafond du palier Agence (30, hypothèse) et la veille revendue se comptent ainsi. |
| **O-8** | Paliers **hors coût d'IA** (BYOK par défaut, DC-11). Le mode `managed` est une option facturée à l'usage, ajoutée seulement après F-EVAL-3. |
| **O-9** | La **veille revendue** est facturée à l'agence, par compte client suivi au-delà du forfait ; l'agence fixe son prix de revente. Annalysa ne facture ni ne démarche jamais le compte client. |

## 1. Résumé

Holo est une **suite de plugins MCP métiers** : un plugin par domaine (accessibilité, délivrabilité, sécurité passive,
assistants IA…), utilisable seul, sur un moteur de preuves commun. Le **plugin Compte** les réunit et donne à une agence
digitale (puis à une ESN) **une équipe d'agents qui travaille son portefeuille de
comptes clients** : un agent cartographie les actifs de chaque compte client, des auditeurs de domaine produisent des
verdicts **prouvés** sur des contrôles (délivrabilité, sécurité passive, obsolescence, traceurs, assistants IA,
lisibilité pour les moteurs IA…) en plus des tests RGAA, un stratège transforme verdicts *Automatiques* et décisions
de revue en **opportunités chiffrées par le moteur dans le catalogue de l'agence**, un commercial prépare le
rendez-vous, un remédiateur exécute une fois la mission signée, et une veille relance tout chaque mois.
**Un contrôleur déterministe bloque toute sortie non prouvée** ; un humain authentifié valide hors du client agent
avant tout envoi.

Le produit réutilise l'existant de Holo-RGAA : moteur Rust (32 crates), Obscura 0.2.4, fusion déterministe où le
modèle ne peut pas contredire une mesure, plugins d'analyse locaux, RAG, remédiation avec approbation, serveurs MCP,
plugin agent, licences, multi-tenant. §5 distingue ce qui se reprend tel quel de ce qui est **à étendre**.

## 2. Problème et opportunité

### 2.1 Problème des agences et ESN [recherche, étude §2]

- **ESN** : activité −1,8 % à −2,1 % en 2025, +1 % attendu en 2026 ; 35 % anticipent une baisse de marge
  opérationnelle ; intercontrat de l'ordre de 11 % (chiffre **fragile**, source unique) ; pression IA sur les TJM
  des profils généralistes.
- **Agences** : secteur très fragmenté ; plus de la moitié des annonceurs français prévoient une baisse de budget
  médias en 2026 ; production banalisée par l'IA ; le new business est plus difficile (48 % le disent) et dépend
  surtout de la recommandation.
- **Conséquence** : il leur faut **plus de chiffre d'affaires par compte client existant**, **du récurrent**, et
  **des missions au forfait argumentées** — sans temps à consacrer à de l'outillage.

### 2.2 Opportunité

- Des obligations créent des budgets, chacune avec sa limite de champ :
  - **EAA** (depuis le 28 juin 2025 ; loi n° 2023-171 art. 16, décret n° 2023-931) : un service est exempté si
    l'entreprise emploie **moins de 10 personnes et** que son chiffre d'affaires **ou** son bilan est **≤ 2 M€**
    (L. 412-13 c. consom.). Contrôle DGCCRF et autorités sectorielles ; sanction : contravention de 5e classe
    (R. 451-4). Les « 50 000 € » parfois cités relèvent d'un **autre régime** (art. 47-1 de la loi 2005-102 : Arcom,
    organismes publics et entreprises au-delà de 250 M€ de CA). [recherche hc-04, à confirmer par un juriste]
  - **AI Act art. 50** : applicable depuis le 2 août 2026, non reporté par l'omnibus (règlement 2026/1744). La
    mention « vous parlez à une IA » (§ 1) incombe au **fournisseur** ; un site qui intègre le widget d'un
    prestataire est déployeur. [recherche hc-04]
  - **CRA** (signalement depuis le 11 septembre 2026, application générale le 11 décembre 2027) : un **site web ou
    un SaaS pur est hors champ** (considérant 12) ; une application installée, mobile ou une bibliothèque distribuée
    y entre. Le fabricant est celui qui commercialise sous son nom : un logiciel sur mesure livré sous la marque du
    compte client fait de ce dernier le fabricant. Levier ESN pour ces seuls cas. [recherche hc-04]
  - Règles d'expéditeurs d'e-mails de Gmail, Yahoo et Microsoft (contractuelles, pas réglementaires).
  - **NIS2** : adoptée en 1re lecture le 17 novembre 2026, **non promulguée**.
- **[hypothèse]** L'offre existante est soit chère et vendue au client final (Siteimprove, de l'ordre de 15 k$/an
  selon une estimation d'agrégateur), soit bon marché et sans preuve (outils d'audit IA pour prospecter, quelques
  dizaines de $/mois, source unique). Aucun acteur identifié ne réunit preuves vérifiables, référentiels
  réglementaires, chiffrage dans le catalogue de l'agence et exécution locale.

## 3. Objectifs et non-objectifs

### Objectifs (6 mois)

| ID | Objectif | Mesure |
|---|---|---|
| O1 | Un **brief de compte** complet, prouvé et chiffré, en **moins de 30 minutes** par compte client | Durée mesurée par la télémétrie d'usage (F-USE-1) chez les agences partenaires |
| O2 | Les opportunités se transforment en devis | ≥ **10 %** des opportunités présentées → devis [hypothèse], calculé par F-OPP-5 |
| O3 | Zéro affirmation non prouvée dans un livrable envoyé | **100 %** (F-CTL-1, F-EVAL-3) |
| O4 | Zéro prix hors catalogue | **100 %** (F-OPP-3, F-EVAL-3) |
| O5 | Adoption | 30 agences actives chaque semaine à M6 [hypothèse] ; ≥ 5 briefs / agence / semaine ; mesuré par F-USE-1 |
| O6 | Ouverture ESN | 2 ESN pilotes avec plan de compte et inventaire de dépendances à M3 |

### Non-objectifs

- Remplacer les suites SEO, les outils de social media, les CMP ou les CRM : on s'y **branche** (recommandation
  transverse « intégrer plutôt que refaire » du volet métiers).
- Analyser les réseaux sociaux ou piloter des campagnes publicitaires.
- Émettre une déclaration de conformité à partir d'un audit partiel (règle déjà codée dans `AuditType`).
- Toute action active sur un actif sans mandat écrit.
- Construire une application desktop dédiée avant J3.
- Base de leads technographique (BuiltWith / Wappalyzer).

## 4. Personas

| Persona | Contexte | Ce qu'il attend | Ce qu'il refuse |
|---|---|---|---|
| **Dirigeant d'agence** (3–30 pers.) | Vend lui-même, peu de temps, marges serrées | Savoir quoi vendre à chaque compte client, un livrable présentable tout de suite | Paramétrer un outil ; un chiffre faux devant un client |
| **Chef de projet / account manager** | Suit 10 à 40 comptes clients | Brief de compte mensuel prêt, alertes avant que le compte client ne les voie | Faux positifs |
| **Directeur de BU ESN** | Intercontrat, TJM sous pression | Plans de compte argumentés, missions au forfait à staffer | Discours marketing sans preuve pour un DSI |
| **Ingénieur d'affaires ESN** | Portefeuille de comptes clients | Brief avant rendez-vous, obligations du compte client | Outil qui lui fait perdre du temps de saisie |
| **Intégrateur / développeur** | Exécute la mission | Correctifs proposés et vérifiés, PR | Correctif appliqué sans revue |
| **Compte client** (destinataire) | Reçoit le brief et la proposition | Preuves compréhensibles, priorités claires | Jargon, alarmisme |
| **Relecteur** (rôle existant) | Pose les décisions de revue et valide les livrables | Preuve et conditions structurées, pas de verdict modèle | — |

## 5. Existant (constaté dans le code)

« Repris » = utilisable tel quel. « **À étendre** » = la brique existe mais est liée au RGAA ou à un autre objet ;
le travail est compté dans les exigences.

| Brique | État | Où |
|---|---|---|
| Moteur d'audit 106 critères, fusion déterministe (erreur ≠ preuve ; déterministe > LLM ; le plus prudent gagne) | **[code]** repris | `rgaa-orchestrator/src/merge.rs`, `pipeline.rs` |
| Plugins d'analyse : contrat « des preuves, jamais un verdict » (R-P1), « aucun appel réseau par un plugin » (R-P3), sidecars JSON-RPC | **[code]** repris ; `tests()` déclare des tests RGAA → **à étendre** aux contrôles (F-REF-1) | `rgaa-analysis/src/plugin.rs`, `capture.rs`, `sidecar.rs` |
| IA locale : OCR, CLIP, transcription + détection de voix, langue, contraste, daltonisme, mouvement | **[code]** repris | `rgaa-analysis-*` |
| Navigateur Obscura 0.2.4 (version citée par les sondes), viewport 320–7680 px, parcours scénarisés | **[code]** repris | `rgaa-obscura/src/config.rs`, `guided.rs`, `listener_probe.rs` |
| **Capture réseau CDP** : seul `Network.enable` existe (pour les cookies). Mesuré hors code en HTTPS sur 3 sites publics : requêtes tierces remontées (9 hôtes tiers sur 10 vus par Chrome) mais **44 % seulement des URL de Chrome** (scripts en module ou injectés manquants) ; événements doublés ; en-têtes de requête vides ; **ni `securityDetails`, ni redirections, ni échec DNS / TLS** ; octets décompressés | **[mesure]** faisable avec réserves, **non câblée** | `rgaa-obscura/src/lib.rs` (`apply_cookies`) ; `docs/wayfinder/research/hc-01-obscura-reseau-https.md` |
| Crawler HTTP avec garde anti-adresses privées ; HTML brut **tronqué à 50 000 octets** | **[code]** repris | `rgaa-spider/src/egress.rs`, `spider_tool.rs` (`HTML_TRUNCATE_LEN`) |
| Lecture de `robots.txt` pour **un seul agent codé en dur** (`rgaa-rs-linkcheck`), afin de filtrer des liens | **[code]** ; l'analyse des directives **par robot** (GPTBot, ClaudeBot…) est **neuve** | `rgaa-orchestrator/src/sitemap_links.rs:72` |
| Comparaison **intra-site** des pages (pas entre sites) | **[code]** | `rgaa-orchestrator/src/site_comparison.rs` |
| RAG référentiel + index de crawl, routage déterministe, escalade sans appel LLM si connaissance insuffisante | **[code]** repris | `rgaa-agent/src/rag/` (`router.rs`, `crawl_writer.rs`) |
| Mémoire conversationnelle LanceDB (feature `vector-store`, active par défaut) | **[code]** repris | `rgaa-agent/src/memory/`, `rgaa-agent/Cargo.toml` |
| Citations versionnées : `Referentiel { test_id, … }` lié aux tests RGAA ; `Crawl { url, captured_at, evidence_hash }` | **[code]** ; **à étendre** : identifiant de contrôle et citation de levier (F-REF-1) | `rgaa-core/src/citations.rs` |
| Registre des mécanismes RGAA avec invariants (`mechanisms.toml`) | **[code]** ; **à étendre** aux contrôles (F-REF-1) | `rgaa-core/src/registry.rs` |
| Remédiation : adaptateurs React / Next / Vue / Angular, cycle de vie | **[code]** repris | `rgaa-remediation/src/{adapters,lifecycle}.rs` |
| Approbations de correctif et de livrable : `PatchProposal` porte `ApprovalState` et un jeton `rgaa-approval-v2-…` signé HMAC-SHA256 ; son empreinte `rgaa-proposal-v2-…` est en SHA-256. `DeliverableApproval` signe HMAC-SHA256 l’identifiant, l’empreinte, le relecteur et la décision. La clé `approval.key` est créée en mode 0600 ; sous Unix, son chargement refuse les liens symboliques, les fichiers non réguliers et les clés lisibles par le groupe ou les autres. Un agent disposant d’un shell sous le même utilisateur peut toujours lire la clé ou lancer `rgaa approve` ; sous Windows, la clé hérite des ACL du répertoire parent (profil par défaut ; ailleurs, celui de `RGAA_APPROVAL_KEY_FILE`), sans restriction à l'utilisateur courant (#605). La commande `rgaa approve` reste hors des outils MCP, qui ne reçoivent ni ne produisent de signature. | **[code]** : `rgaa deliver` vérifie l’approbation sur le spool et réserve celle-ci ; `--send` simule par défaut et `--confirm` envoie par SMTP après une nouvelle vérification des octets du spool. Une simulation ou un échec SMTP ne consomme pas l’approbation. `ensure_approved` reste à brancher à l’application des correctifs ; la page de revue à trois cibles (F-CTL-3) reste à réaliser (issue #573). Pas de file d’attente, de reprise ni de gestion DKIM/SPF par Holo. La signature d’approbation de `PatchProposal` couvre `proposal_id` et `proposal_hash`, **pas** `approver` ; `DeliverableApproval` signe le relecteur. | `rgaa-remediation/src/{proposals,deliverable}.rs`, `rgaa-cli/src/commands/{approve,deliver}.rs` |
| Écarts `baseline::compare` entre deux `AuditBundle` ; priorité sur des `NonConformity` | **[code]** ; **à étendre** aux contrôles (F-REF-1) | `rgaa-remediation/src/{baseline,priority}.rs` |
| Lint statique des sources | **[code]** repris | `rgaa-linter` |
| Serveurs MCP stdio + HTTP ; 13 outils (`audit_url`, `analyze`, `run_analysis_plugin`, `remediate`, `verify_fix`, `igt`, `lint_static`…) | **[code]** repris | `rgaa-mcp/src/server.rs`, `tools/` |
| Plugin `rgaa-consultant` : 4 agents, 16 skills dont `visual-remediation` | **[code]** repris | `rgaa-rs/plugins/rgaa-consultant/` |
| Multi-tenant par `org_id` ; API par clé et par organisation | **[code]** (#549) | `rgaa-storage/migrations/003_tenancy.sql` à `011_*`, `rgaa-api/src/routes.rs` |
| Lots (1 000 URL max, TTL 24 h) + webhooks signés — **dans `rgaa-api`, avec Postgres** ; aucune commande de lot dans la CLI | **[code]** | `rgaa-api/src/batch.rs`, `webhook.rs` |
| Licences : `Tier` Free / Professional / Team ; `Feature` StaticLint / FullAudit / Remediation / Igt / Batch ; quotas **quotidiens** | **[code]** ; paliers de §8.1 et plafond par compte client **neufs** (F-DIST-4) | `rgaa-license/src/tiers.rs`, `rgaa-cli/tests/license_gate.rs` |
| Modes IA `Off`, `Byok`, `Managed` ; fournisseurs multiples | **[code]** repris | `rgaa-core/src/provider.rs` (`LlmMode`) |
| Réponses LLM enregistrées et rejouées en CI (échec dur si absent) | **[code]** repris | `rgaa-holo/src/cassette.rs` |
| Rapports PDF, déclarations 12 pays ; **aucune marque blanche** (logo, couleurs) | **[code]** ; marque blanche **neuve** (F-VEI-3) | `rgaa-report` |
| **Harnais d'évaluation agentique complet** | **Partiel** : rejeu cassette-only des réponses LLM et vérification d'invariants dans `rgaa-test-corpus` ; le verdict final de l'agent et les prix catalogue ne sont pas évalués | `plugins/rgaa-consultant/tests/README-eval.md` |
| Évaluation des plugins par SkillEvaluator 1.3.1 sans clé | **[mesure]** du 2026-12-02 : skills de `rgaa-consultant` (16), `acces-accessibility` et `rgaa-codex` chargées par les 7 agents profilés ; qualité 86–93/100 ; Tier 1 sur `skills/audit` 9/9, 4 remarques de schéma ; **non câblée en CI** | ADR 0006 |
| Collecte DNS (MX / TXT), certificat TLS, analyse de dépôts, documents PDF, données d'organisation | **Absents** | — |

## 6. Architecture produit cible

```
                ┌──────────────── Surfaces ────────────────┐
                │ client agent desktop (MCP + plugin) · CLI │
                │ API REST · webhooks · PDF · page de revue │
                └───────────────────┬──────────────────────┘
   Plugins de domaine (skills, agents, commandes — orchestration seulement, DC-4)
   a11y · deliv · secu · obso · ia · moteurs-ia · traceurs · perf · design · video · depot
   Plugin Compte : onboarding · cartographe · stratège · commercial · veille
                                    │ un seul moteur MCP, outils groupés par domaine (S-2)
 ┌──────────────────────────────────┴───────────────────────────────────┐
 │ Moteur (Rust) — instance gérée par agence, UE (DC-9, DC-10)           │
 │  Mesure : orchestrateur + plugins + collecteurs (page, réseau,        │
 │           domaine, dépôt) → preuves hachées dans le bundle            │
 │  Référentiels : tests RGAA + contrôles, en données (F-REF-1)          │
 │  Opportunités : règles verdict / décision de revue → offre ; catalogue │
 │  Garde-fous : fusion, contrôleur, approbation hors bande, R1–R14      │
 │  Stockage : comptes clients, actifs, écarts, catalogue, leviers       │
 │            (Postgres) ; mémoire conversationnelle (LanceDB)           │
 └───────────────────────────────────────────────────────────────────────┘
```

Principes :
1. **Les agents orchestrent et rédigent ; le moteur mesure, rend les verdicts *Automatiques*, chiffre et contrôle.**
2. **Toute preuve est prise par notre outil et hachée** (R4 du PRD Europe), y compris pour les contrôles démarrant
   en *Assisté* : c'est pourquoi des **collecteurs minimaux** (réseau, domaine) sont livrés dès J0a.
3. **Un contrôle *Assisté* rend `review`** et passe par une décision de revue (R1, R7) avant de fonder une
   opportunité présentée au compte client.
4. **Les outils exposés aux agents lisent et demandent ; ils n'écrivent ni statut, ni prix, ni validation** (R7, R9,
   R10). Les écritures humaines passent par la page de revue, hors du client agent (D2, R5).

## 7. Règles non négociables

Les règles **R1 à R7 du PRD Europe s'appliquent telles quelles** à tous les contrôles, pas seulement aux tests
RGAA. S'y ajoutent :

- **R8** **Pas d'opportunité sans verdict *Automatique* ou décision de revue, et aucun des deux sans preuve.** Le
  moteur refuse de créer une opportunité dont la chaîne ne remonte pas à une preuve hachée. (F-OPP-2)
- **R9** **Les prix ne viennent que du catalogue validé.** Le moteur refuse une fourchette absente du catalogue ;
  aucun outil exposé à un agent n'écrit de prix. (F-OPP-3, F-ONB-3)
- **R10** **Rien ne part chez le compte client sans approbation d'un relecteur authentifié, hors du client agent**
  (brief, proposition, devis, e-mail, PR). Un traitement planifié produit des brouillons, jamais un envoi. (F-CTL-3,
  F-VEI-1, F-VEI-3)
- **R11** **Le contrôleur s'exécute sur toute sortie destinée au compte client** ; une sortie bloquée ne peut pas
  être soumise à validation. (F-CTL-1)
- **R12** **Prospect : passif.** Est passif ce que ferait un visiteur anonyme : naviguer, lire, accepter ou refuser
  une bannière de consentement, lire les enregistrements DNS publics et le certificat. Est actif, et refusé par le
  moteur sans mandat enregistré : envoyer un formulaire, se connecter, brancher un connecteur, ouvrir une PR, lire
  un dépôt privé. Un mandat ne couvre jamais les systèmes d'un tiers. (F-CPT-2)
- **R13** **Tout levier réglementaire porte son texte, son état, sa date et sa source** ; un texte non promulgué est
  présenté comme tel ; un levier non revu par un humain n'est pas utilisable. (F-LEV-1)
- **R14** **Les estimations de performance issues d'Obscura sont structurelles** (poids, requêtes, formats), jamais
  présentées comme des Core Web Vitals. (F-AUD-8)

## 8. Offre et tarification

### 8.1 Paliers — structure arrêtée (hc-09, O-1 à O-9), montants [hypothèse]

| Palier | Pour qui | Contenu | Prix |
|---|---|---|---|
| **Gratuit** | Découverte, audit ponctuel | Tous les plugins de domaine, moteur local (`.mcpb` ou CLI), BYOK ; ni instance gérée, ni plugin Compte, ni marque blanche ; rapports marqués Annalysa (O-6) | 0 € |
| **Agence** | S1 | Tous les plugins de domaine + plugin Compte ; instance gérée (Confort) ; jusqu'à N comptes clients suivis (O-7 ; N = 30 [hypothèse]) ; marque blanche, opportunités, catalogue, veille | [hypothèse] 79–149 €/mois (étude : ≈ 50–150 €) ; fixé après F-EVAL-3 (O-2) |
| **Veille revendue** | S1 | Chaque compte client suivi au-delà de N, facturé à l'agence ; l'agence fixe son prix de revente (O-9) | [hypothèse] 3–5 €/compte client suivi/mois, marge à calculer (§8.2) |
| **ESN** | S2 | Même suite, même unité ; plan de compte, dépôt et SBOM | [ouvert jusqu'à J2] (O-4) |

Tous les paliers s'entendent **hors coût d'IA** (O-8). **Souveraine** est une option sur devis, ajoutée à un palier
(O-3).

Correspondance avec le PRD Europe : l'**offre Souveraine** exclut tout agent d'un éditeur tiers ; dans Holo Compte,
elle se limite donc à la **CLI et à l'API** en mode `off` ou `byok` vers un modèle hébergé par l'agence. Le travail
en **client agent desktop** envoie des données à l'éditeur de l'agent : il relève de l'**offre Confort**, même en
`byok`. Les deux points sont à dire à l'agence avant l'installation. En J0a / J0b, toutes les agences partenaires sont en Confort (instance gérée, DC-9).

### 8.2 Coût de l'IA et marge

- Mesure de référence existante : **≈ 0,13 $ par page** en effort `low` sous Mistral Large 4, 83 % du coût en sortie
  [mesure, PRD Europe §8.2], **RGAA seul**. Le coût par compte client (cartographie + auditeurs + stratège +
  commercial) est **[ouvert]** : il est mesuré en J0a sur les comptes dorés (F-EVAL-3) avant de fixer un prix.
- En BYOK (défaut, DC-11), le coût est payé par l'agence ; F-USE-1 le compte sur l'instance gérée.
- Clé de l'agence par défaut ; petits modèles pour le tri, grands pour le jugement ; repli sans appel quand la
  connaissance est insuffisante (`router.rs`).
- La marge du palier Veille revendue (3–5 €) n'est pas calculée : elle dépend du coût mesuré et du mode (`managed`
  ou `byok`).

## 9. Exigences fonctionnelles

Priorités : **P0** = J0a–J1 · **P1** = J2 · **P2** = J3. **Fait** = livré dans le code. Le jalon de chaque P0 est
donné au §12.

### 9.1 Comptes clients, actifs, mandat et données (`F-CPT`)

| ID | Exigence | Prio | Critère d'acceptation |
|---|---|---|---|
| F-CPT-1 | Tables `comptes_clients` et `actifs` (URL, domaine, dépôt, type) avec `org_id`, index `(org_id, …)` | P0 | Migration `012_*` ; un compte client d'une autre organisation renvoie 404 |
| F-CPT-2 | Statut **prospect / client** par compte client ; **mandat** enregistré (portée, date, signataire, document) ; refus serveur des actions actives sans mandat (R12) | P0 | Test serveur par action active listée en R12 |
| F-CPT-3 | Import de portefeuille (CSV, liste d'URL) | P0 | 30 comptes clients importés en < 2 min |
| F-CPT-4 | Conservation et purge selon DC-12 : bundles pendant le suivi + 12 mois ; prospects purgés à 12 mois ; captures et DOM complets des deux derniers passages seulement | P0 | Purge vérifiée en base et dans les bundles |
| F-CPT-5 | Modèle de **DPA** Holo → agence et **registre des traitements** fournis à l'agence | P0 | Documents validés par un juriste (hc-10) avant J0b |
| F-CPT-6 | Jetons d'accès (dépôts, connecteurs) stockés hors base en clair, jamais journalisés, révocables | P1 | Test : aucun jeton dans les journaux ni les bundles |

### 9.2 Onboarding de l'agence (`F-ONB`)

| ID | Exigence | Prio | Critère d'acceptation |
|---|---|---|---|
| F-ONB-1 | Agent qui **propose un brouillon de catalogue** à partir du site de l'agence, de ses références et de documents fournis | P0 | Brouillon `catalogue.toml` produit en < 15 min ; aucun prix inventé (champs vides si absents des sources) |
| F-ONB-2 | **9 gabarits d'offres** livrés (maintenance prouvée, conformité EAA e-commerce, délivrabilité, mesure et consentement, assistants IA, lisibilité moteurs IA, sous-titrage, design system, dossier marchés publics) | P0 | Chaque gabarit valide les invariants du catalogue en CI |
| F-ONB-3 | **Validation explicite** de chaque offre et de chaque prix par un relecteur de l'agence, sur la page de revue | P0 | Une offre non validée n'est jamais citée (R9) — test |
| F-ONB-4 | Mémoire d'agence : ton, secteurs, références | P1 | Réutilisée par l'agent commercial |

### 9.3 Référentiels et leviers (`F-REF`, `F-LEV`)

| ID | Exigence | Prio | Critère d'acceptation |
|---|---|---|---|
| F-REF-1 | **Abstraction des référentiels** : un contrôle a un identifiant qualifié (`deliv.spf`, …), un niveau d'automatisation et des fixtures, déclarés en données avec invariants CI comme `registry.rs` ; `Citation`, `baseline::compare`, la priorité et le trait de plugin acceptent un contrôle | P0 | Un contrôle de délivrabilité traverse capture → verdict → bundle → écart → citation, en test d'intégration |
| F-LEV-1 | **Registre minimal de leviers** versionné dans le dépôt (texte, état, date, source, date de revue humaine) | P0 | Invariant CI : aucun levier sans source ni date ; levier non revu inutilisable (R13) |

### 9.4 Cartographie (`F-CAR`)

| ID | Exigence | Prio | Critère d'acceptation |
|---|---|---|---|
| F-CAR-1 | Inventaire des actifs d'un compte client : sites, sous-domaines liés, documents, vidéos, assistant IA détecté, outils détectés | P0 | Sur comptes dorés : ≥ 90 % des actifs attendus |
| F-CAR-2 | Respect de `robots.txt`, garde anti-adresses privées réutilisée | P0 | Test : URL privée refusée |
| F-CAR-3 | Détection de stack (CMS, bibliothèques, versions exposées) via capture réseau, en-têtes et marqueurs HTML | P0 | ≥ 90 % des stacks des comptes dorés reconnues, 0 version inventée |

### 9.5 Mesure et collecteurs (`F-MES`)

| ID | Exigence | Prio | Critère d'acceptation |
|---|---|---|---|
| F-MES-1 | **Capture réseau** dans `rgaa-obscura` (`analyze`, `capture_analysis_page`) : URL, type, statut, en-têtes de réponse, octets ; **dédup par `requestId`** | P0 | Fixture locale : nombre de requêtes et octets exacts, aucun doublon ; octets étiquetés « décompressés » ; redirections et échecs réseau déclarés hors de portée (hc-01) |
| F-MES-2 | **Collecteur Domaine** : SPF, DMARC, MX (`hickory-resolver`, résolveur public explicite), certificat TLS (émetteur, validité, SAN, lu même expiré ; reqwest + rustls existants, `x509-cert`), en-têtes HTTP ; garde `forbidden_domain` → `public_http_url` → `PublicResolver`. **Seule source du certificat** (Obscura ne l'expose pas, hc-01) | P0 | Fixtures DNS / TLS, dont certificat expiré ; URL à IP privée littérale refusée (hc-02) |
| F-MES-3 | Chaque collecte est **hachée et versée au bundle** (R4) | P0 | Toute preuve citée a un hash vérifiable |
| F-MES-4 | Mode crawler **sans troncature** (ou limite relevée) pour la comparaison HTML brut / rendu | P1 | Page de 200 Ko comparée sans faux « invisible » |
| F-MES-5 | **Collecteur Dépôt** (sous mandat) : manifestes (Cargo, npm, composer, Maven, pip), dépendances, fins de vie ; requête de vulnérabilités connues **seulement si le mandat l'autorise** (la liste des dépendances part vers une base tierce) | P1 | Sur 3 dépôts de test : inventaire complet ; sans autorisation, aucune requête sortante |
| F-MES-6 | Parcours de consentement accepter / refuser via `guided.rs` (passif au sens de R12) | P1 | Traceurs avant / après correctement séparés sur fixture |

### 9.6 Auditeurs de domaine (`F-AUD`)

Chaque domaine déclare ses contrôles **en données** (F-REF-1) : identifiant, source de capture, seuils, niveau
d'automatisation, fixtures. L'impact utilisateur reste posé par le relecteur (R3).

| ID | Domaine | Prio | Niveau de départ | Critère d'acceptation |
|---|---|---|---|---|
| F-AUD-1 | Accessibilité RGAA / EAA | — | **Fait** ; présenté dans un brief seulement après la levée de D9 (DC-2) | — |
| F-AUD-2 | Délivrabilité (SPF, DMARC, MX) | P0 | Automatique | Fixtures pass / fail pour chaque contrôle |
| F-AUD-3 | Sécurité passive (en-têtes via F-MES-1 / F-MES-2, certificat via F-MES-2, versions exposées) | P0 | Automatique | Fixtures pass / fail pour chaque contrôle |
| F-AUD-4 | Obsolescence (fins de vie de CMS et bibliothèques) | P0 | Automatique, sur F-CAR-3 et une liste de fins de vie datée et sourcée | Fixtures pass / fail |
| F-AUD-5 | Assistants IA (mention IA visible, prestataire, accessibilité du widget) ; le levier AI Act distingue fournisseur et déployeur (hc-04) | P0 | Assisté | Rappel ≥ 70 % sur comptes dorés |
| F-AUD-6 | Lisibilité pour les moteurs IA : directives **par robot** dans `robots.txt` (code neuf) ; contenu absent du HTML brut | P0 (robots) / P1 (brut-rendu) | Automatique | Fixtures par robot (GPTBot, ClaudeBot, PerplexityBot…) |
| F-AUD-7 | Traceurs et consentement ; l'inventaire est un **minimum** (Obscura ne charge pas tous les scripts, hc-01) et présenté comme tel | P1 | Automatique (avant consentement) / Assisté (bannière) | Fixtures |
| F-AUD-8 | Performance structurelle et éco-conception (RGESN en P2) | P1 | Automatique | Fixtures ; aucun libellé « Core Web Vitals », LCP, INP ou CLS dans les sorties (R14) — test |
| F-AUD-9 | Design system (couleurs, polices, composants réellement utilisés) | P1 | Automatique | Fixtures |
| F-AUD-10 | Vidéo (sous-titres, transcriptions) | P1 | Existant (plugin média) | — |
| F-AUD-11 | Contenu (obsolescence, doublons, lisibilité) | P2 | Assisté | Calibration de la famille de preuve |
| F-AUD-12 | UX et parcours (sous mandat) ; aucune page authentifiée envoyée à une API externe (NF-1 Europe) | P2 | Assisté | Calibration ; test : mode `managed` refusé sur page authentifiée |
| F-AUD-13 | ESN : inventaire de dépôt ; levier CRA seulement pour un produit installé ou distribué dont le compte client est fabricant (hc-04) | P1 | Automatique (inventaire) / Assisté (criticité) | 3 dépôts de test |

### 9.7 Opportunités (`F-OPP`)

| ID | Exigence | Prio | Critère d'acceptation |
|---|---|---|---|
| F-OPP-1 | Crate `rgaa-opportunites` : règles **verdict / décision de revue → offre** en données (`opportunites.toml`), fonctions pures, **sans appel LLM** (ADR 0004) | P0 | Invariants CI : chaque règle cite des contrôles existants et des offres existantes |
| F-OPP-2 | Opportunité = offre × actif × levier × « pourquoi maintenant » × preuves | P0 | R8 vérifiée par test ; un levier vient de F-LEV-1 |
| F-OPP-3 | Fourchettes **uniquement** issues du catalogue validé | P0 | R9 vérifiée par test |
| F-OPP-4 | Classement par **impact utilisateur** (tests RGAA) ou **impact métier** (contrôles) **posé par le relecteur** (V-5) ; estimation machine affichée comme proposition, jamais utilisée pour trier | P0 | Même règle que `priority.rs`, étendue aux contrôles (F-REF-1) |
| F-OPP-5 | Cycle de vie : proposée → présentée → devis → gagnée / perdue ; motif de perte ; saisi par l'agence | P1 | O2 calculé depuis ce cycle |
| F-OPP-6 | Suggestion des 2–3 offres phares de l'agence à partir de tout son portefeuille | P1 | Visible au tableau de bord agence |

### 9.8 Commercial (`F-COM`)

| ID | Exigence | Prio | Critère d'acceptation |
|---|---|---|---|
| F-COM-1 | **Brief de compte** : état prouvé, écarts depuis le passage précédent (absents au premier passage), 3 opportunités, questions à poser | P0 | O1 : < 30 min par compte client ; passe F-CTL-1 |
| F-COM-2 | Proposition et brouillon de devis dans le format de l'agence | P1 | Prix = catalogue (R9) ; passe F-CTL-1 |
| F-COM-3 | E-mail SMTP d’accompagnement avec le livrable approuvé en pièce jointe | P1 | `rgaa deliver --send --to <adresse>` simule par défaut ; l’envoi exige `--confirm`, une approbation F-CTL-3 valide sur les octets du spool et une configuration SMTP privée (R10). Pas de file d’attente ni de reprise ; DKIM/SPF ne sont pas gérés par Holo. |

### 9.9 Veille (`F-VEI`)

| ID | Exigence | Prio | Critère d'acceptation |
|---|---|---|---|
| F-VEI-1 | Relance mensuelle des pages publiques via les lots de `rgaa-api` sur l'instance gérée (DC-10), déclenchée par timer ; produit des **brouillons** de brief | P0 | 30 comptes clients relancés sans intervention ; aucun envoi automatique (R10) |
| F-VEI-2 | Écarts calculés par `baseline::compare` étendu (F-REF-1), pas par le modèle | P0 | Fixtures d'écart sur contrôles et tests RGAA |
| F-VEI-3 | **Marque blanche** (logo, nom, couleurs de l'agence) dans `rgaa-report` — fonctionnalité neuve | P0 | PDF conforme au gabarit et accessible (NF-7) ; passe F-CTL-1 et F-CTL-3 |
| F-VEI-4 | Alertes (certificat < 30 jours, nouveau traceur, régression) par webhook signé | P1 | Fixture par type d'alerte ; signature vérifiée |
| F-VEI-5 | Veille réglementaire : agent qui **propose** des mises à jour de F-LEV-1, **revues par un humain** | P1 | Aucun levier publié sans revue (R13) |

### 9.10 Remédiation (`F-REM`)

| ID | Exigence | Prio | Critère d'acceptation |
|---|---|---|---|
| F-REM-1 | Accessibilité : `remediate`, `verify_fix`, `visual-remediation` | — | **Fait** |
| F-REM-2 | Correctifs de configuration (en-têtes, CSP, cache) et DNS (SPF, DMARC) proposés sous forme de texte prêt à appliquer | P1 | Vérification par re-collecte |
| F-REM-3 | Montées de version de dépendances en PR sur le dépôt du compte client (sous mandat) | P2 | PR ouverte seulement après approbation (R6) ; tests du dépôt verts avant proposition |

### 9.11 Contrôleur et validation (`F-CTL`)

| ID | Exigence | Prio | Critère d'acceptation |
|---|---|---|---|
| F-CTL-1 | Contrôleur **déterministe** dans le moteur : chaque affirmation référence une preuve existante, chaque prix existe dans le catalogue, chaque levier vient de F-LEV-1 | P0 | Sortie bloquée sinon (R11) ; test par cas de blocage |
| F-CTL-2 | Relecture par agent (extension de `verification-reviewer`) des formulations : alarmisme, promesse de conformité, jargon | P1 | Remarques jointes à la demande de validation |
| F-CTL-3 | **Page de revue à trois cibles et approbation** (V-1 à V-6) : `ReviewEvent` étendu (aujourd'hui rattaché à un critère, auteur en texte libre, sans empreinte de preuve, `rgaa-core/src/types.rs:59`) en un événement de revue portant **cible** (test RGAA, contrôle, livrable), **compte personnel**, **empreinte de la preuve ou du livrable**, version du contrôle, signature ; **approbation** généralisant `ApprovalState` **sans jeton public** : la preuve d'approbation des correctifs est une signature (HMAC) sous une clé du relecteur, vérifiée à chaque application par `ensure_approved` ; **cible** : aucune étape d'application de correctif ne s'exécute sans elle (tant que #573 n'a pas branché `ensure_approved` dans chaque étape d'application des correctifs, la porte n'est pas active) ; la porte d'un livrable destiné à un compte client est `ensure_sendable`, déjà branchée dans `rgaa deliver` ; un livrable destiné à un compte client n'a **pas** d'état `NotRequired` (cet état, qui laisse passer `ensure_approved` sans signature, reste réservé aux propositions de correctif de code) ; **exigences ouvertes avant de dire la porte fermée** : (a) pour `PatchProposal` seulement, la signature ne couvre pas l'identité de l'approbateur (compte personnel ou clé par relecteur), donc l'approbateur affiché n'est pas prouvé ; `DeliverableApproval` signe déjà le relecteur ; (b) la clé est hors de portée de l'utilisateur système de l'agent (autre utilisateur, trousseau du système ou confirmation du système), sinon la garantie se limite aux outils MCP ; **report** selon V-4. Le modèle de données appartient au socle commun (C-2), l'interface des livrables vient en J0a. Jamais d'écriture par un outil d'agent | P0 | Tests : un outil MCP ne peut produire ni décision, ni approbation, ni jeton, et ne le reçoit jamais (test de contrat sur le fil, qui ne couvre **pas** un agent doté d'un shell) ; une approbation enregistrée sous un autre approbateur que celui signé est refusée ; une approbation signée avec une autre clé est refusée ; l'empreinte approuvée = l'empreinte envoyée ; une preuve modifiée d'un octet ou une nouvelle version du contrôle rouvre la revue ; une approbation n'est jamais reportée |

### 9.12 Évaluations (`F-EVAL`)

| ID | Exigence | Prio | Critère d'acceptation |
|---|---|---|---|
| F-EVAL-1 | **Comptes dorés** dans `rgaa-test-corpus` : sites de test à défauts connus, verdicts attendus, opportunités attendues pour un catalogue type | P0 | 5 comptes dorés à J0a, 30 à J1 |
| F-EVAL-2 | Rejeu des appels LLM par `cassette.rs` en CI | P0 | Zéro appel réel en CI |
| F-EVAL-3 | Seuils **bloquants dès J0a** pour les invariants déterministes : preuves 100 %, prix catalogue 100 %. Rappel et faux verdicts **mesurés** à J0a, **bloquants à partir de 30 comptes dorés** (J1) avec intervalle de confiance publié ; coût par compte client mesuré | P0 | CI rouge si un seuil bloquant est franchi |
| F-EVAL-4 | Toute correction humaine d'une sortie devient un cas d'évaluation | P1 | Compteur visible |
| F-EVAL-5 | **SkillEvaluator Tier 1 en CI** sur chaque plugin de la suite (accessibilité existants, plugins de domaine, plugin Compte), sans clé de modèle : qualité, schéma, sécurité, Harness Check Claude Code et Codex ; version épinglée | P0 | CI rouge si un contrôle requis échoue ou si un plugin n'est pas chargé par Claude Code ou Codex ; socle commun (C-2) |
| F-EVAL-6 | **SkillEvaluator Tier 2** sur le catalogue de la suite (`--catalog`) : recouvrement entre skills d'un même plugin et entre plugins | P1 | Dès 3 plugins de domaine ; recouvrement signalé en revue de PR |
| F-EVAL-7 | **SkillEvaluator Tier 3** : apport de chaque plugin mesuré avec et sans lui, sur des tâches tirées des comptes dorés, `holo-mcp` déclaré dans `evals/environment/mcp_servers.toml` ; jamais de données de compte client | P1 | Apport publié par plugin ; non bloquant jusqu'à une référence établie, puis bloquant sur régression |

### 9.13 Distribution, infrastructure et usage (`F-DIST`, `F-INFRA`, `F-USE`)

| ID | Exigence | Prio | Critère d'acceptation |
|---|---|---|---|
| F-DIST-1 | **Moteur MCP unique, outils groupés par domaine** (S-2) : `a11y.*` (existants), `deliv.*`, `secu.*`, `obso.*`, `ia.*`, `moteurs_ia.*`, `traceurs.*`, `perf.*`, `design.*`, `video.*`, `depot.*`, et `compte.*` (`list_comptes_clients`, `cartographier_compte_client`, `auditer_compte_client` qui appelle les groupes actifs, `opportunites_compte_client`, `brief_de_compte`, `veille_ecarts`, `demander_validation` — crée une demande, ne valide rien) ; un groupe n'est exposé que si son plugin est installé et que la licence le couvre | P0 | Même résultat via MCP, CLI et API (F-PLG-4) ; un groupe non licencié n'apparaît pas dans la liste des outils ; aucun outil n'écrit un statut, un prix ou une approbation (test) |
| F-DIST-2 | **Un plugin agent par domaine** (skills, agents, commandes, activation de son groupe d'outils) et un **plugin Compte** (commande `/brief <compte client>`, agents d'onboarding, de cartographie, stratège, commercial, veille) ; orchestration seulement ; chaque plugin de domaine fonctionne sans le plugin Compte | P0 | Test CI : aucun montant ni identifiant de règle d'opportunité dans les skills (DC-4) ; chaque plugin de domaine passe un audit ponctuel sans compte client |
| F-DIST-3 | Claude Desktop : extension **`.mcpb` signée par plateforme** (`rgaa-mcp` + Obscura embarqués, clé BYOK dans le trousseau de l'OS). Claude Code et Codex : marketplace + `install.sh` corrigé (Windows, vérification `.sha256`, clé hors fichier en clair) (hc-03) | P0 | Installation < 10 min sur poste vierge, mesurée sur macOS et Windows |
| F-DIST-4 | Licence : **une `Feature` par plugin de domaine** et une pour le plugin Compte (S-5) ; palier gratuit = plugins de domaine en local, sans plugin Compte (O-6) ; **plafond en comptes clients suivis** dans le mois (O-7 ; le mécanisme actuel ne connaît que des quotas quotidiens) | P0 | Un groupe d'outils sans `Feature` est refusé ; le plugin Compte est refusé au palier gratuit ; le (N+1)e compte client suivi du mois est compté en veille revendue, pas bloqué — tests |
| F-DIST-5 | Connecteurs sous mandat (Search Console, GA4, CRM) par **appel direct des API officielles**, scopes en lecture seule, un OAuth par compte client ; les serveurs MCP des éditeurs exigent un utilisateur connecté et ne servent pas à la veille (hc-05). La bibliothèque publicitaire de Meta est publique : lue avec notre jeton, hors mandat | P1 | Autorisation explicite du compte client, révocable (F-CPT-6) ; vérification de l'app OAuth Google obtenue |
| F-DIST-6 | Application desktop dédiée | P2 | Seulement si demandée (§3 non-objectifs) |
| F-INFRA-1 | **Instance gérée par agence** (DC-9) : provisionnement API + Postgres sur OVHcloud UE, sauvegardes, mises à jour, supervision, purge (DC-12), révocation ; partagée avec l'instance Confort du PRD Europe (socle commun, C-2) | P0 | Instance d'agence créée et détruite par script en < 30 min ; sauvegarde restaurée en test ; aucune donnée d'une agence lisible depuis une autre |
| F-USE-1 | **Télémétrie d'usage** sur l'instance gérée : durées, nombre de briefs, coût d'IA, sorties corrigées ; agrégats sans contenu, prévus au contrat de l'agence ; rien en CLI ni en Souveraine (NF-3 Europe) | P0 | Aucun contenu de page, prompt, réponse ni nom de compte client dans les agrégats — test |

### 9.14 ESN (`F-ESN`)

| ID | Exigence | Prio | Critère d'acceptation |
|---|---|---|---|
| F-ESN-1 | Plan de compte : obsolescence, sécurité passive, EAA, AI Act, CRA si applicable (hc-04), avec leviers de F-LEV-1 | P1 | Plan produit sur 3 comptes dorés ESN ; passe F-CTL-1 |
| F-ESN-2 | Opportunités transformées en **forfaits** ; appariement avec les compétences disponibles si l'ESN fournit sa base | P2 | Sur un compte doré ESN, chaque forfait renvoie à une opportunité existante |

## 10. Exigences non fonctionnelles

| ID | Exigence | Critère |
|---|---|---|
| NF-1 | Collecte des pages publiques sur l'instance gérée en UE ; collecte sous mandat sur le poste de l'agence (DC-10) ; auto-hébergement complet en offre Souveraine ; aucune page authentifiée envoyée à une API externe | Aucun contenu de page envoyé à un service de Holo hors passerelle LLM `managed` ; test sur F-AUD-12 |
| NF-2 | Isolation par organisation sur toutes les nouvelles tables | Tests 404 inter-organisations |
| NF-3 | Journaux **sans** contenu de page, prompt, réponse ni jeton | Revue des journaux + test F-CPT-6 |
| NF-4 | Brief de compte pour un compte client de 10 pages en < 30 min ; veille de 30 comptes clients en < 1 nuit | Mesuré par F-USE-1 |
| NF-5 | Coût d'IA par compte client mesuré et borné | Mesuré par F-USE-1 ; alerte si dérive > 20 % |
| NF-6 | Mode dégradé : panne LLM → contrôles *Automatiques* complets, *Assistés* en `review` cause `llm_unavailable` | Test de panne simulée (repris de F-LLM-10) |
| NF-7 | Livrables (PDF, page de revue) **accessibles** | Audit RGAA de nos propres livrables |
| NF-8 | Reproductibilité : même compte client, même capture → mêmes verdicts *Automatiques* | Test de rejeu |
| NF-9 | Transparence IA : un livrable rédigé avec un modèle le dit à l'agence ; l'agence reste éditrice de ce qu'elle envoie | Mention présente dans chaque brouillon — test |

## 11. Indicateurs

| Indicateur | Source | Cible fin J0b | Cible M6 |
|---|---|---|---|
| Agences actives / semaine | F-USE-1 | 3–5 | 30 [hypothèse] |
| Briefs / agence / semaine | F-USE-1 | ≥ 3 | ≥ 5 |
| Briefs réutilisés en rendez-vous réel | Entretien agence | ≥ 2 agences sur 5 (DC-7) | — |
| Opportunités → devis | F-OPP-5 | mesurer | ≥ 10 % [hypothèse] |
| Sorties corrigées par l'humain avant envoi | F-USE-1, F-EVAL-4 | mesurer | en baisse continue |
| Affirmations sans preuve dans un livrable envoyé | F-CTL-1 | 0 | 0 |
| Coût d'IA par compte client | F-USE-1 | mesurer | stable ± 20 % |
| Rétention mensuelle des agences payantes | Facturation | — | ≥ 90 % |

## 12. Jalons

**Plugins livrés par jalon** (S-4) :

| Jalon | Plugins de domaine | Plugin Compte |
|---|---|---|
| Existant | Accessibilité (`rgaa-consultant`, `acces-accessibility`, `rgaa-codex`) | — |
| J0a | **Délivrabilité**, **Sécurité passive** (collecteur Domaine, sans Obscura) | Socle : portefeuille, catalogue, opportunités, contrôleur |
| J0b | **Lisibilité moteurs IA** (robots), **Assistants IA** | Brief de compte, onboarding |
| J1 | Obsolescence, Traceurs et consentement, Performance et éco-conception, Design system, Vidéo | Veille, marque blanche |
| J2 | Dépôt et SBOM (ESN), connecteurs (Search Console, GA4, CRM) | Plan de compte ESN |
| J3 | Plugins écrits par les agences (sidecars + skills), place de marché ; **Tier 1 SkillEvaluator obligatoire avant publication** | — |

**Aucune date** (C-3) : le **socle commun** se fait avant le lancement du pilote M1 ; J0a commence après ce lancement,
selon le séquencement de prd-05. Les jalons suivants s'enchaînent par leurs portes, pas par le calendrier.

| Jalon | Prérequis | Contenu | Porte de sortie |
|---|---|---|---|
| **Socle commun** (avant M1) | prd-05 (séquencement du pilote) | F-INFRA-1 ; modèle de données de F-CTL-3 dans la page de revue (F-VIS-8/9) ; lanceur d'évaluation agentique + F-EVAL-2 ; **F-EVAL-5** (SkillEvaluator Tier 1 sur les plugins d'accessibilité existants) | Instance Confort opérationnelle ; une décision de revue peut cibler un test, un contrôle ou un livrable ; une évaluation agentique rejouée en CI |
| **J0a — socle Holo Compte** | Pilote M1 lancé ; hc-01, hc-02, hc-06, hc-08 fermés | F-REF-1, F-LEV-1, F-CPT-1/2/4, F-MES-2/3, F-CAR-2, F-AUD-2/3, F-OPP-1 à 4, F-CTL-1, F-CTL-3 (interface), F-EVAL-1/3 (5 comptes dorés), F-DIST-1, F-USE-1 | Un brief de compte prouvé et chiffré sur chaque compte doré ; invariants preuve 100 % et prix 100 % tenus ; coût par compte client mesuré |
| **J0b — agences partenaires** | hc-10 (mandat, DPA) validé ; hc-07 arbitré (hc-03 fermé) | F-CPT-3/5, F-ONB-1/2/3, F-CAR-1, F-AUD-5/6 (robots), F-COM-1, F-DIST-2/3/4 ; **3–5 agences partenaires sous mandat** | Porte de DC-7 (≥ 2 agences sur 5 à 6 semaines) ; sinon arrêt et repli de DC-1 ; si franchie, financement (C-6) |
| **J1 — ouverture payante** | hc-09 arbitré | F-MES-1, F-CAR-3, F-AUD-4 (obsolescence), F-VEI-1/2/3, F-AUD-6 (brut-rendu)/7/8/9/10, F-MES-4/6, F-COM-2/3, F-EVAL (30 comptes dorés, seuils de rappel bloquants) | ≥ 10 agences payantes [hypothèse] ; seuils d'évaluation tenus |
| **J2 — ESN** | DC-8 (une ESN demandeuse) ; conditions Meta (Q6) si F-DIST-5 les utilise | F-MES-5, F-AUD-13, F-ESN-1, F-DIST-5, F-REM-2, F-VEI-4/5, F-OPP-5/6, F-CPT-6, RGESN, calibration des 3 contrôles *Assistés* les plus utilisés | Opportunités → devis ≥ 10 % ; 2 ESN pilotes |
| **J3** | — | Skills et sidecars écrits par les agences, benchmark multi-sites, capturer une fois / évaluer N référentiels, F-REM-3, F-AUD-11/12, F-ESN-2, F-DIST-6 si demandé, mode poste sans serveur (DC-9) si demandé | 30 agences actives / semaine |

## 13. Risques

| Risque | Effet | Parade |
|---|---|---|
| Un verdict faux présenté par l'agence à son compte client | Perte de confiance définitive | R8, R11, F-EVAL-3, *Assisté* → `review` |
| Capacité partagée avec le pilote Europe | Retard des deux | C-1 à C-3 : socle commun seul avant M1, aucune date, aucun recrutement avant la porte de J0b (C-6) |
| Hypothèse DC-1 fausse (les agences n'utilisent pas le brief) | Produit sans usage | Critère d'échec de DC-7 à la fin de J0b |
| Banalisation par les assistants IA génériques | Pas de raison de payer | Montrer la preuve dans chaque livrable ; fusion déterministe |
| Dispersion sur trop de domaines | Qualité moyenne partout | Contrôles en données avec fixtures obligatoires ; porte par jalon |
| Réglementation mouvante (NIS2 non promulguée, date de l'AI Act, champ du CRA) | Leviers erronés | R13, F-LEV-1 revu par un humain ; Q12, Q13 |
| Action active sur un prospect ou sur le système d'un tiers | Risque pénal (art. 323-1) | R12 appliquée par le serveur, pas par la skill ; mandat validé par un juriste (hc-10) |
| Données de prospects conservées sans base légale | Risque RGPD | F-CPT-4 et F-CPT-5 en P0, avant J0b |
| Coût d'IA par compte client trop élevé | Marge négative en `managed` | Mesure en J0a avant tout prix ; BYOK par défaut ; routage par taille de modèle |
| Obscura ne charge pas toutes les ressources (44 % des URL de Chrome, hc-01) | F-CAR-3 et F-AUD-4 manquent des bibliothèques ; F-AUD-7 incomplet | Présenter ces inventaires comme des minimums ; hc-01 constitue la preuve d'échec qui permet d'évaluer Chrome pour ces contrôles (règle du registre) |

## 14. Questions ouvertes

| # | Question | Ticket | Pour quand |
|---|---|---|---|
| Q1 | ~~Nom commercial~~ **Tranchée** : Annalysa (O-5), sous réserve de la recherche d'antériorité | hc-09, hc-12 | — |
| Q2 | La page de revue du pilote Europe (F-VIS-8) sert-elle aussi aux contrôles et aux livrables ? Qui est relecteur dans une agence de 3 personnes ? | hc-07 | J0b |
| Q3 | ~~Quelle dépendance DNS / TLS pour le collecteur Domaine ?~~ **Répondue** : `hickory-resolver` + reqwest/rustls existants + `x509-cert` | hc-02 | — |
| Q4 | ~~Format du paquet pour client agent desktop~~ **Répondue** : `.mcpb` signé par plateforme + marketplace ; reste à mesurer la durée d'installation | hc-03 | — |
| Q5 | ~~Prix par compte client ou par agence~~ **Tranchée** : par agence et comptes clients suivis, en paliers (O-1) ; montants après F-EVAL-3 (O-2) | hc-09 | J0b |
| Q6 | Conditions de l'API de la bibliothèque publicitaire de Meta pour un usage commercial (couverture connue ; conditions non lues, 403) | hc-05 | J2 |
| Q7 | ~~Serveurs MCP officiels~~ **Répondue** : GA4, HubSpot, Pipedrive, Salesforce oui ; Search Console et Meta non | hc-05 | — |
| Q8 | Seuils et sanctions de l'EAA : **répondue sous réserve** (§2.2) ; confirmation par un juriste | hc-04, hc-10 | J0b |
| Q9 | Modèle de mandat agence → compte client, DPA, conservation des prospects (juriste) | hc-10 | J0b |
| Q10 | ~~Où tourne l'instance~~ **Tranchée** : instance gérée en UE (DC-9, DC-10) | hc-06 | — |
| Q11 | ~~Télémétrie face au PRD Europe~~ **Tranchée** : compatible avec NF-3 Europe (« zéro télémétrie **par défaut** ») ; agrégats sur l'instance gérée, prévus au contrat de l'agence ; rien en CLI ni en Souveraine | hc-06 | — |
| Q12 | ~~Date de l'AI Act art. 50~~ **Répondue** : 2 août 2026, non reportée | hc-04 | — |
| Q13 | « Fabricant » au sens du CRA : **répondue sous réserve** (§2.2) ; cas de l'outil interne non tranché | hc-04, hc-10 | J2 |

## 15. Relation avec le PRD Holo-RGAA Europe

| Point | Position |
|---|---|
| D1 (Souveraine / Confort) | Repris ; le client agent desktop relève de Confort (§8.1) |
| D2, R5, R7 (aucun outil d'agent n'écrit un statut ; relecteur authentifié hors bande) | Repris et étendus aux prix (R9) et aux livrables (R10, F-CTL-3) ; aucun outil `valider_*` exposé aux agents |
| D4 (pilote sans multi-tenant) | Sans conflit : D4 vise le pilote ; Holo Compte tourne en une instance gérée par agence (DC-9) et n'utilise `org_id` que pour l'isolation |
| D5 (premier pilote = cabinets d'audit RGAA) | **Inchangé et prioritaire.** Avant le lancement de M1, Holo Compte ne mobilise que le socle commun (C-1, C-2), qui sert aussi le pilote |
| F-VIS-8/9 (page de revue de M1) | Une seule page, trois files (tests, contrôles, livrables) ; son modèle de données porte cible, compte personnel, empreinte et signature dès la conception (C-2, V-1, V-6) |
| D6 (Mistral Large 4 juge la pertinence par défaut en mode desktop ; computer use = guidage) | Repris pour les tests RGAA ; même règle pour les contrôles *Assistés* |
| D9 (pas de démonstration avant corrections de contraste, liens, types d'audit, transverses, méthodologies) | Applicable à tout usage réel : F-AUD-1 n'entre dans un brief qu'après ces corrections |
| NF-1 (Confort : instance et données UE OVHcloud ; pas de page authentifiée vers une API externe) | Repris : l'instance gérée de DC-9 **est** l'instance Confort ; NF-1, F-AUD-12 |
| NF-3 (zéro télémétrie par défaut) | Compatible : F-USE-1 est activée par contrat sur l'instance gérée, rien ailleurs (Q11) |
| F-PLG-4 (pas de logique métier dans les plugins) | Repris comme DC-4, ADR 0004 et test F-DIST-2 |
| F-LLM-5, F-BILL-2 (journal d'usage `managed`) | Couvrent le mode `managed` ; F-USE-1 couvre BYOK |

## 16. Journal des révisions

| Version | Date | Changement |
|---|---|---|
| v1 | 2026-12-02 | Première version, à partir des cinq volets d'analyse et du code vérifié |
| v1.1 | 2026-12-02 | Contre-revue adversariale intégrée : outil `valider_sortie` retiré au profit de `demander_validation` + F-CTL-3 (R7, D2) ; J0 redécoupé en J0a / J0b avec prérequis et critère d'échec (DC-7) ; §5 distingue « repris » et « à étendre » (robots, approbation, écarts, priorité, citations, registre, licences, marque blanche, lots dans l'API) ; ajout de F-REF-1, F-LEV-1, F-CTL-3, F-CPT-5/6, F-USE-1, NF-9, DC-9 ; F-CAR-3 et F-CPT-4 passés en P0 ; R10, R12, R14 précisées et reliées à des exigences ; offre Souveraine corrigée ; EAA (microentreprises), CRA (fabricants), AI Act (date) requalifiés ; F-EVAL-3 : seuils statistiques bloquants à 30 comptes dorés ; chiffres de marché requalifiés en hypothèses ; vocabulaire aligné sur `GLOSSARY.md` |
| v1.2 | 2026-12-02 | Recherches hc-01 à hc-05 reportées : §2.2 (EAA : textes, seuil « < 10 personnes et ≤ 2 M€ », sanction, 50 000 € hors EAA ; AI Act art. 50 en vigueur, fournisseur / déployeur ; CRA hors champ pour sites et SaaS) ; §5 capture réseau mesurée en HTTPS ; F-MES-1/2, F-AUD-3/5/7/13, F-DIST-3/5, F-ESN-1 précisées ; risque Obscura requalifié ; Q3, Q4, Q7, Q12 répondues, Q8 et Q13 sous réserve juriste |
| v1.3 | 2026-12-02 | Grilling hc-06 : DC-1 à DC-9 arrêtées (DC-1 avec repli veille ; DC-2 = maintenance prouvée, EAA après D9 ; DC-3 au niveau le plus haut permis ; DC-7 porte précisée ; DC-8 ESN conditionnelles ; DC-9 remplacée par l'instance gérée UE) ; ajout de DC-10 (lieu des collectes), DC-11 (BYOK par défaut), DC-12 (sous-traitance et conservation) ; ADR 0004 acceptée ; Q10 et Q11 tranchées ; NF-1, F-CPT-4, F-USE-1, F-VEI-1 et §15 alignés |
| v1.4 | 2026-12-02 | Grilling hc-08 (§0.1, C-1 à C-6) : socle commun seul avant M1 (F-INFRA-1, modèle de données de F-CTL-3, lanceur d'évaluation + F-EVAL-2) ; aucune date pour J0a / J0b, séquencement selon prd-05 ; ajout de F-INFRA-1 ; F-MES-1, F-CAR-3, F-AUD-4 à J1 ; DC-2 ajustée ; aucun recrutement avant la porte de J0b |
| v1.5 | 2026-12-02 | Grilling hc-07 (§0.2, V-1 à V-6) : page de revue unique à trois files ; tout membre authentifié relecteur ; *Approbation* et *Impact métier* ajoutés au glossaire ; report des décisions à preuve et version inchangées ; même signature pour les trois cibles ; F-CTL-3, F-OPP-4, R10 et §15 alignés |
| v1.6 | 2026-12-02 | Rappel du porteur : l'idée est une **suite de plugins MCP pour tous les domaines**. DC-1 reformulée ; §0.3 (S-1 à S-5) ; ADR 0005 (un moteur, des plugins de domaine) ; §1, §6, F-DIST-1/2/4 et §12 (plugins par jalon) réécrits ; terme *Plugin de domaine* au glossaire |
| v1.7 | 2026-12-02 | Demande du porteur : évaluer les plugins avec NVIDIA SkillEvaluator. S-6, ADR 0006, F-EVAL-5 (Tier 1 en CI, P0, socle commun), F-EVAL-6 (Tier 2, P1), F-EVAL-7 (Tier 3, P1) ; mesure sans clé sur les plugins existants (§5) ; Tier 1 obligatoire pour les plugins d'agences (J3) |
| v1.8 | 2026-12-02 | Grilling hc-09 (§0.4, O-1 à O-9) : vente en paliers, tous plugins inclus, unité = comptes clients suivis ; montants après F-EVAL-3 ; Confort par défaut, Souveraine sur devis ; palier gratuit local sans plugin Compte ; paliers hors IA ; veille revendue facturée à l'agence ; nom **Annalysa** (hc-12) ; §8.1, F-DIST-4, Q1, Q5 alignés |
| v1.9 | 2026-12-03 | F-CTL-3 : l'approbation est une **signature** sous une clé du relecteur, et non plus un jeton public (audit ponytail, PR #577) ; limites reconnues : clé en fichier (protège des outils MCP, pas d'un agent avec shell) et approbateur hors de la signature ; §5 et critères d'acceptation alignés ; `ensure_approved` à brancher dans l'étape d'application (issue #573) |

## 17. Vocabulaire

Les termes propres à ce PRD sont définis dans `GLOSSARY.md`, section « Comptes clients des agences » : *Agence*,
*Compte client*, *Prospect*, *Mandat*, *Actif*, *Contrôle*, *Catalogue*, *Opportunité*, *Levier*, *Brief de compte*,
*Écart*, *Compte doré*, ainsi qu'*Approbation*, *Impact métier* et *Compte client suivi*. Le nom de la suite est **Annalysa** (O-5). *Verdict* et *Décision de revue* s'appliquent aux contrôles comme aux tests RGAA. Le mot
« constat » n'est pas employé (le glossaire l'évite) ; « compte » seul désigne le compte personnel d'un relecteur.
« Plan de compte » est le terme commercial usuel des ESN et désigne un livrable pour un compte client.

## Sources

Les sources externes (marché, prix, réglementation) sont listées avec leur fiabilité dans
[etude-existant-offres-agences-esn.md](etude-existant-offres-agences-esn.md) et
[recommandations-metiers-agences.md](recommandations-metiers-agences.md). Les faits de code sont référencés en §5.
