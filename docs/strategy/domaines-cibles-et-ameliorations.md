# Domaines couvrables à terme et améliorations du socle

> Statut : analyse (2026-12-02), compagnon de [socle-audits-metiers-agences-esn.md](socle-audits-metiers-agences-esn.md).
> **Confronté au marché dans [etude-existant-offres-agences-esn.md](etude-existant-offres-agences-esn.md)**  : les priorités y sont revues (§6.2 de l'étude).
> Méthode : partir de **ce que le moteur sait capter et mesurer** (vérifié dans le code via basemind), en déduire les
> domaines atteignables, puis les **améliorations** qui ouvrent chaque nouveau domaine. Un domaine n'est listé que
> si on peut dire quelle brique le mesure. **En cas de désaccord, le code gagne.**
> **Vocabulaire** : volet d'analyse antérieur aux termes de `GLOSSARY.md` (section « Comptes clients des agences »). Lire « constat » comme *verdict* (machine) ou *décision de revue* (humain), « compte » comme *compte client*. Le document normatif est le [PRD Holo Compte](PRD-holo-compte-agences-esn.md).

## 1. Le raisonnement

Un domaine d'audit = **une capture** (ce qu'on observe) + **un référentiel** (ce qu'on exige) + **des évaluateurs**
(qui tranchent). Le RGAA n'est qu'un référentiel posé sur des captures qui, elles, sont génériques. La valeur
à long terme n'est donc pas le nombre de référentiels, mais le nombre de **captures** dont on dispose : chacune
nourrit plusieurs domaines à la fois.

## 2. Inventaire des capacités existantes

| # | Capacité | Où (code) | Générique au-delà du RGAA ? |
|---|---|---|---|
| C1 | DOM rendu + styles calculés | `rgaa-analysis/src/capture.rs` (`DomSnapshot`) | Oui : SEO, design system, contenu |
| C2 | Arbre d'accessibilité | `AxTree`, `rgaa-browser-tools/src/ax_tree.rs` | Oui : structure, parcours, agents IA |
| C3 | Capture d'écran pleine page, viewport 320–7680 px | `rgaa-obscura/src/config.rs` (`Viewport`), `cdp_pool.rs` (`setDeviceMetricsOverride`) | Oui : responsive, design, vision |
| C4 | Parcours scénarisés : naviguer, cliquer, remplir, touche, assertion d'état, capture | `rgaa-obscura/src/guided.rs` (`GuidedStep`) | **Oui, très** : tunnels, formulaires, consentement |
| C5 | Sondes comportementales : popups, redirections, écouteurs, orientation, mouvement, flash, clavier | `rgaa-obscura/src/*_probe.rs`, `rgaa-rules/src/keyboard_probes.rs` | Partiel : UX intrusive, redirections SEO |
| C6 | Crawl multi-pages, sitemap, robots, garde anti-SSRF, détection d'éléments transverses | `rgaa-spider`, `sitemap_links.rs`, `egress.rs`, `transverse.rs` | Oui : tous les audits de site |
| C7 | Analyse statique de sources + adaptateurs React/Next/Vue/Angular + correctifs avec approbation | `rgaa-linter`, `rgaa-remediation/src/adapters.rs`, `proposals.rs` | Oui : qualité de code, dette |
| C8 | IA locale : OCR (ocrs, PP-OCRv5), CLIP, empreinte perceptuelle, ASR + VAD, détection de langue, simulation daltonisme, contraste pixel | `rgaa-analysis-images/src/models.rs`, `-media`, `-lang`, `-colorvision`, `-contrast` | Oui : contenu, médias, marque |
| C9 | Juge LLM avec RAG (référentiel + index de crawl) et citations versionnées | `rgaa-agent/src/rag/`, `rgaa-core/src/citations.rs` | Oui : tout critère « Assisté » |
| C10 | Lecteur d'écran réel (NVDA) en sidecar | `rgaa-sidecar-screenreader` | Non (accessibilité) |
| C11 | Preuves hachées, bundle, écarts dans le temps, cycle de vie, multi-tenant, licences, batch + webhooks signés | `rgaa-core/src/audit_bundle.rs`, `baseline.rs`, `003_tenancy.sql`, `rgaa-api/src/batch.rs` | Oui : socle de tout produit |
| C12 | Rapports multi-pays, PDF | `rgaa-report` | Partiel : le livrable réglementaire est RGAA |
| C13 | **Trafic réseau CDP** : requêtes, type, statut, en-têtes de réponse, octets | Obscura 0.2.4, **vérifié**, non câblé (`finding/obscura-network-events`) | **Oui, clé** : 6 domaines en dépendent |

Absent aujourd'hui (vérifié) : analyse des **documents** téléchargeables (PDF, Office), collecte **hors navigateur**
(DNS, TLS, mail), analyse des **dépendances** d'un dépôt, données **d'organisation**, applications **mobiles**,
comparaison **entre sites**.

## 3. Améliorations du socle (ce qu'il faut construire)

Classées par **nombre de domaines débloqués**, pas par difficulté.

| Id | Amélioration | Débloque | Effort | Vérifié faisable ? |
|---|---|---|---|---|
| **I1** | **Capture réseau** dans `rgaa-obscura` (dédup par `requestId`, poids, tiers, en-têtes, statuts) | Éco-conception, performance structurelle, traceurs, sécurité passive, stack, martech, hébergement | M | **Oui** (mesuré) |
| **I2** | **Capturer une fois, évaluer N référentiels** : persister la capture (DOM, AX, réseau, captures) dans le bundle et rejouer les évaluateurs sans recrawler | Tous ; divise le coût marginal d'un nouveau référentiel | M | À concevoir (le bundle stocke aujourd'hui résultats et preuves, pas la capture brute) |
| **I3** | **Référentiel en données** (identifiants qualifiés, périmètres, mécanismes) — A1–A3 de la spec | Tous | M | Amorce existante (`Citation::Referentiel`) |
| **I4** | **Parcours métier** : bibliothèque de scénarios `GuidedTest` (consentement accepter/refuser, tunnel d'achat, formulaire de contact, inscription) | Traceurs avant/après consentement, UX/conversion, accessibilité des parcours, non-régression fonctionnelle | S–M | Oui : les étapes existent (`ClickRef`, `FillRef`, `AssertState`) |
| **I5** | **Collecteur `Domaine`** hors navigateur : DNS, MX, SPF/DKIM/DMARC, certificat TLS, en-têtes HTTP, IP → hébergeur/pays | Sécurité passive, délivrabilité e-mail, souveraineté d'hébergement | S | Partiel : le crawler résout déjà les noms (`egress.rs`, `PublicResolver`) mais rien ne lit MX/TXT ni le certificat |
| **I6** | **Collecteur `Dépôt`** : manifestes (Cargo, npm, composer, Maven, pip) → SBOM, fin de vie, vulnérabilités connues (base OSV), licences ; présence de tests et de CI | Qualité logicielle, supply chain, Cyber Resilience Act, dette | M | Partiel : `rgaa-linter` parcourt déjà des sources |
| **I7** | **Collecteur `Documents`** : PDF/Office liés depuis le site (structure, balisage, langue, texte, date) | Accessibilité documentaire (EAA), contenu obsolète, SEO documentaire | M | Non (aucun parseur PDF dans le workspace) |
| **I8** | **Comparaison entre sites** : même référentiel sur client + concurrents, écarts normalisés | Benchmark commercial pour **tous** les domaines | S | Les briques existent ; `site_comparison.rs` est intra-site |
| **I9** | **Veille continue** : audits planifiés + alertes sur écart (régression, nouveau tiers, certificat qui expire) | Récurrence de revenu (TMA, run), argument « on surveille pour vous » | S | Batch + webhooks signés existent |
| **I10** | **Remédiation hors DOM** : correctifs de configuration (en-têtes nginx/Apache, CSP, cache), de CMS (WordPress, Drupal), de dépendances (montée de version) | Transforme les domaines ESN en missions chiffrables | M–L | Le cycle `PatchProposal` + approbation se réutilise |
| **I11** | **Collecteur `Organisation`** via API publiques officielles : SIRENE, BODACC, marchés publics (BOAMP / DECP), offres d'emploi tech | Moteur d'urgence et ciblage commercial (pas un audit technique) | S–M | Non vérifié |
| **I12** | **Calibration par famille de preuve** (concept défini dans `GLOSSARY.md`, non retenu pour le pilote) | Crédibilité des domaines « Assistés » (UX, contenu, marque) | M | Méthode documentée |
| **I13** | **Matrice d'appareils** : profils mobile/tablette/desktop (viewport, user-agent, tactile) ; ralentissement réseau/CPU | Responsive, mobile-first, performance | S | Viewport oui ; bridage non vérifié sous Obscura |

**Mise en garde performance** : Obscura n'est pas Chrome. Ses temps de rendu ne sont pas comparables aux Core Web
Vitals. Règle à appliquer : Obscura fournit les **mesures structurelles** (poids, nombre de requêtes, formats
d'image, cache, scripts bloquants) ; les **mesures terrain** viennent des données publiques d'usage réel de Chrome
(CrUX) via un collecteur, ou d'un Chrome admis par la règle du registre (preuve d'échec sous Obscura).

## 4. Carte des domaines couvrables

Légende automatisation (vocabulaire du `GLOSSARY.md`) : **A** Automatique, **As** Assisté, **I** Irréductible
(dominant). Horizon : **H1** ≤ 6 mois après I1–I3, **H2** 6–18 mois, **H3** au-delà.

### 4.1 Domaines « agence digitale »

| Domaine | Ancrage (pourquoi un budget existe) | Captures | Améliorations | Auto. | Horizon | Missions typiques |
|---|---|---|---|---|---|---|
| **Accessibilité numérique** (RGAA, EAA, EN 301 549, WCAG 2.2) | Obligation légale, EAA applicable au privé depuis juin 2025 | C1–C10 | I7 (documents), mapping WCAG 2.2 | A/As | **Existant** → H2 pour documents | Audit, mise en conformité, déclaration, formation, recette |
| **Éco-conception** (RGESN) | Loi REEN, référentiel public ; achats publics responsables | C1, C3, C13 | I1, I3 | A/As | **H1** | Refonte sobre, déclaration d'éco-conception, budget de poids |
| **Performance structurelle** | Lien coût d'acquisition / vitesse ; référencement | C13, C3 | I1, I13 (+ CrUX) | A | **H1** | Optimisation front, images, cache, CDN |
| **Consentement & traceurs** | RGPD / ePrivacy, lignes directrices CNIL, sanctions publiques | C4, C13 | I1, **I4** (accepter/refuser) | A | **H1** | Mise en conformité CMP, plan de taggage, passage server-side |
| **SEO technique & découvrabilité** | Trafic organique ; recherche par IA générative | C1, C5 (redirections), C6, C8 (langue) | I1 (statuts, liens cassés), I3 | A/As | **H1** | Refonte SEO, migration sans perte, données structurées |
| **Contenu & éditorial** | Lisibilité, multilingue, obsolescence | C1, C8 (langue, OCR), C9 (RAG crawl), `similarite.rs` | I7, I12 | As | H2 | Stratégie éditoriale, FALC, traduction, élagage |
| **Médias & vidéo** | Portée (sous-titres = audience + SEO + accessibilité) | C8 (ASR, VAD), `rgaa-analysis-media` | — | As | H1 | Sous-titrage, transcription, plan média |
| **UX & parcours de conversion** | Taux de transformation, abandon de tunnel | C3, C4, C5, C9 | **I4**, I13, I12 | As/I | H2 | Refonte de tunnel, tests utilisateurs, optimisation des formulaires |
| **Design system & cohérence de marque** | Coût de maintenance, cohérence multi-sites | C1 (styles calculés), C3, C8 (CLIP, couleurs), C6 (transverse) | I2, I8 | As | H2 | Création / rationalisation de design system |
| **Martech & data** | Fiabilité de la mesure, coût des outils | C13 | I1, I4 | A/As | H2 | Audit analytics, CDP, gouvernance de tags |

### 4.2 Domaines « ESN »

| Domaine | Ancrage | Captures | Améliorations | Auto. | Horizon | Missions typiques |
|---|---|---|---|---|---|---|
| **Stack & obsolescence** | Composants en fin de vie = risque + coût | C13 (bibliothèques servies), sondes JS (globales), C7 | I1, I6 | A | **H1** (site) / H2 (dépôt) | Migration, montée de version, refonte, TMA |
| **Sécurité passive & hygiène** | NIS2, assurance cyber, exigences clients grands comptes | C13 (en-têtes, contenu mixte, scripts tiers sans SRI) | I1, **I5** | A | H1–H2 | Durcissement, mise à niveau, audit sécurité (actif : **sous mandat seulement**) |
| **Qualité logicielle & supply chain** | Cyber Resilience Act (SBOM, gestion des vulnérabilités) pour qui édite du logiciel | C7 | **I6**, I10 | A/As | H2 | SBOM, politique de dépendances, CI/CD, dette |
| **Hébergement & souveraineté** | Transferts hors UE (RGPD), exigences publiques, coût cloud | C13 (domaines tiers), I5 (IP → hébergeur/pays) | I1, I5 | A | H2 | Plan de migration souveraine, rationalisation de tiers |
| **Délivrabilité & identité de domaine** | E-mails transactionnels perdus, usurpation | I5 (SPF/DKIM/DMARC, MX) | I5 | A | H2 | Configuration mail, protection de marque |
| **Résilience & run** | Disponibilité, régressions après déploiement | C11 (écarts), C4 (parcours rejoués) | **I9**, I4 | A | H2 | Supervision, recette automatisée, contrat de run |
| **Applications mobiles** | EAA couvre aussi les apps ; RAAM côté public | — | Nouveau collecteur (store + binaire) | As | **H3** | Audit et refonte d'app — coût d'entrée élevé, à ne lancer que sur demande |

### 4.3 Domaine transverse : intelligence de compte

Pas un audit technique, mais ce qui transforme les constats en pipeline commercial : **I11** (données publiques
d'organisation), **I8** (benchmark), **I9** (veille). Il alimente le moteur d'urgence de la spec (§4.3).

## 5. Effet de levier : une capture, plusieurs domaines

| Capture | Domaines nourris |
|---|---|
| **C13 réseau (I1)** | éco-conception, performance, traceurs, sécurité passive, stack, martech, hébergement (7) |
| **C4 parcours (I4)** | traceurs (avant/après consentement), UX, accessibilité des parcours, run (4) |
| **C1 DOM + styles** | accessibilité, SEO, design system, contenu (4) |
| **C8 IA locale** | accessibilité, contenu, médias, marque (4) |
| **I5 domaine** | sécurité, délivrabilité, souveraineté (3) |
| **I6 dépôt** | qualité logicielle, supply chain, stack (3) |

**Conclusion** : I1 + I2 + I4 sont les trois investissements qui ouvrent le plus de domaines. I2 (capturer une fois)
est ce qui rend chaque domaine supplémentaire presque gratuit à l'exécution : un seul crawl, N rapports.

## 6. Feuille de route proposée

| Vague | Améliorations | Domaines livrables | Pourquoi cet ordre |
|---|---|---|---|
| **V1** | I3, I1, I2 | Éco-conception, performance structurelle, SEO technique, stack (site) | Le plus de domaines pour le moins de nouvelles briques ; RGESN valide l'abstraction |
| **V2** | I4, I8, I9 | Traceurs & consentement, benchmark, veille continue | Parcours + comparaison + récurrence = arguments commerciaux les plus forts pour une agence |
| **V3** | I5, I6, I10 | Sécurité passive, souveraineté, délivrabilité, supply chain, remédiation de configuration | Bascule vers les budgets DSI / RSSI des ESN |
| **V4** | I7, I12, I13, I11 | Documents, contenu, UX, design system, intelligence de compte | Domaines « Assistés » : crédibles seulement avec calibration |
| **V5** | collecteur mobile | Applications mobiles | Coût élevé ; uniquement sur demande client avérée |

## 7. Garde-fous valables pour tous les domaines

1. **Pas de domaine sans fixtures pass/fail** dans `rgaa-test-corpus` et sans invariants du registre : c'est ce qui
   rend l'accessibilité crédible, et doit valoir pour chaque nouveau référentiel.
2. **Un domaine « Assisté » n'affiche pas de taux de conformité** sans calibration (I12) : il affiche une maturité
   et des preuves.
3. **Passif par défaut, actif sous mandat** : les domaines sécurité et résilience ne testent activement que des
   actifs pour lesquels l'agence détient une autorisation écrite.
4. **Mesures terrain ≠ mesures Obscura** (§3, mise en garde performance).
5. **R-P1 et R-P3 restent intactes** : les plugins produisent des preuves, et seuls les collecteurs accèdent au réseau.
