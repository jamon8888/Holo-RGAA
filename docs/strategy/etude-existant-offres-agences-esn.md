# Étude de l'existant et réalité business des agences digitales et ESN

> Statut : étude (2026-12-02), troisième volet après [socle-audits-metiers-agences-esn.md](socle-audits-metiers-agences-esn.md)
> et [domaines-cibles-et-ameliorations.md](domaines-cibles-et-ameliorations.md).
> **Fiabilité des sources** : beaucoup de chiffres viennent de blogs, d'éditeurs ou d'agrégateurs (prix estimés) ;
> chaque chiffre porte sa source en fin de document, et ceux qui sont fragiles sont signalés. Les prix proposés en §6
> sont des **hypothèses à valider par entretiens**, pas des résultats.
> **Vocabulaire** : volet d'analyse antérieur aux termes de `GLOSSARY.md` (section « Comptes clients des agences »). Lire « constat » comme *verdict* (machine) ou *décision de revue* (humain), « compte » comme *compte client*. Le document normatif est le [PRD Holo Compte](PRD-holo-compte-agences-esn.md).

## 1. Verdict en cinq lignes

1. Ces entreprises n'achètent pas « des audits » : elles achètent du **pipeline** et de la **marge**. Un outil qui
   ne se traduit pas en missions signées ou en revenus récurrents ne passera pas le budget.
2. Le marché de l'**audit automatique pour prospecter** existe déjà, il est **encombré et bon marché** (≈ 30–60 $/mois).
   S'y positionner en frontal, c'est se battre sur le prix contre des outils à base d'IA sans preuve.
3. Notre différence défendable est ailleurs : **preuves vérifiables + référentiels réglementaires + chiffrage dans le
   catalogue de l'agence + exécution locale / souveraine**. Personne dans les catégories étudiées ne réunit les quatre.
4. Le levier commercial n°1 de ces entreprises reste la **recommandation et les clients existants**. Le produit doit
   donc viser d'abord le **développement des comptes existants** (vente additionnelle, run récurrent), la
   prospection à froid ensuite.
5. Sur les 17 domaines identifiés, **6 à 7 valent d'être construits** ; les autres sont mieux traités par intégration
   (SEO, cookies, technographie) que par concurrence.

## 2. La réalité business (France, 2025–2026)

### 2.1 ESN

| Fait | Valeur | Source / fiabilité |
|---|---|---|
| Activité des ESN en 2025 | **−1,8 % à −2,1 %** (≈ 34,3 Md€) | Numeum (bilan déc. 2025, puis observatoire Numeum–Xerfi) — fiable |
| Prévision ESN 2026 | **+1 %** (≈ 34,6 Md€), marché numérique global +3 % | Numeum–Xerfi — fiable |
| Marges | **35 %** des ESN anticipent une baisse de marge opérationnelle au S1 2026 | Numeum–Xerfi — fiable |
| Moteurs | IA générative (12 % des projets clients en 2025) et souveraineté numérique | Numeum — fiable |
| Intercontrat | ≈ **11 %**, durée moyenne ≈ 41 jours | Étude Cobalt citée par un blog — fragile |
| TJM médian consultant IT | ≈ **580 €/jour** ; profils rares (IA, cyber) 1 200–2 000 € | Grilles publiées par des sites spécialisés — ordre de grandeur |
| Pression IA | 75 % des clients exigent des gains de productivité liés à l'IA ; pression sur les TJM des profils généralistes | Enquête citée par la presse spécialisée — moyen |
| Forfait vs régie | un jour au forfait se vend **20–30 % plus cher** ; seuil de marge brute visé 35 % en régie, 45 % au forfait | Guides de pilotage d'ESN — ordre de grandeur |

**Ce que ça veut dire** : une ESN moyenne a des consultants en intercontrat, des TJM sous pression et une marge qui
baisse. Elle cherche à **vendre du forfait** (meilleure marge, moins d'intercontrat), à **packager** ses
savoir-faire et à **justifier ses budgets** auprès des DSI par des obligations (cyber, souveraineté). Un outil qui
produit des missions forfaitisées argumentées par des preuves répond directement à ces trois besoins.

### 2.2 Agences digitales

| Fait | Valeur | Source / fiabilité |
|---|---|---|
| Structure | Secteur très fragmenté ; ~70 % des agences interrogées comptent **2 à 5 personnes** | Panorama 2024 (blog, petit échantillon) — fragile mais cohérent avec l'INSEE (concentration forte au sommet) |
| Budgets des annonceurs | **Plus de la moitié** des annonceurs français prévoient une baisse de leur budget médias en 2026 | Union des marques / WFA / Ebiquity, relayé par e-marketing.fr — fiable |
| Marge nette | ≈ **13 %** en moyenne ; meilleures marges chez les agences qui ont **réduit leur catalogue** | Promethean Research (1 452 dirigeants, international), cité par un blog — moyen |
| IA | 59 % des agences lancent des produits fondés sur l'IA ; 31 % la trouvent plus chère que prévu ; risque de banalisation de la production facturée au temps passé | Digiday 2026 — moyen |
| Acquisition | La recommandation reste la **1re source** de nouveaux clients (41 % à 75 % selon les enquêtes) ; 48 % trouvent le new business plus difficile en 2026 qu'en 2025 | SparkToro, CallRail, RSW/US, MarketingProfs — moyen, convergent |

**Ce que ça veut dire** : le dirigeant d'une petite agence fait lui-même la vente, n'a pas le temps de paramétrer un
outil, et voit sa production banalisée par l'IA. Il gagne en marge s'il se **spécialise**, et ses nouveaux clients
viennent surtout de **clients existants**. Un outil pour lui doit être **sans configuration**, produire un
livrable présentable tout de suite, et l'aider à **vendre plus à ses clients actuels** et à **se spécialiser**.

## 3. Cartographie de l'existant

### 3.1 Les sept catégories d'offres

| Catégorie | Exemples | Qui achète | Prix observés | Forces | Faiblesses vis-à-vis de notre idée |
|---|---|---|---|---|---|
| **A. Plateformes qualité web** | Siteimprove, Silktide | L'annonceur (grand compte, public) | Siteimprove : non publié, **≈ 15 k$/an en moyenne**, 12–70 k$ pour le seul module accessibilité (estimations Vendr) ; Silktide : non publié, ≈ 400–600 $/mois estimés | Multi-domaines (accessibilité, SEO, contenu, perf), surveillance continue | Vendu au client final, pas à l'agence ; pas de chiffrage d'opportunités ; SaaS hors souveraineté |
| **B. Audits IA pour prospecter** | SEOptimer, LeadPilot, AuditPitch, Pitchsite, WebAudit AI | Petite agence, freelance | SEOptimer : **29 / 39 / 59 $/mois** (marque blanche, formulaire de capture de leads à 59 $) | Rapide, en marque blanche, génère e-mails et propositions | Surtout SEO/design ; preuves faibles ou invérifiables ; aucune valeur réglementaire ; plafond de prix bas |
| **C. Technographie / intelligence commerciale** | BuiltWith, Wappalyzer | Équipes commerciales | Wappalyzer 250–850+ $/mois ; BuiltWith 295–995 $/mois | Listes de sites par technologie, historique | Détecte la stack, ne juge rien ; pas d'audit ni de chiffrage |
| **D. Outils experts accessibilité (FR)** | Asqatasun (AGPL, gratuit), Tanaguru (conseil + moteur libre), Access42 (formation, certification), Ara (DINUM) | Auditeurs, secteur public | Outils gratuits ; la valeur est dans la prestation | Légitimité RGAA, communauté | Un rapport automatique seul ne justifie pas un taux de conformité ; pas de couche business |
| **E. Scanners cookies** | Axeptio, CookieYes, Usercentrics, Cookie-Script | Toutes tailles | **Scans gratuits** : ce sont des produits d'appel pour vendre un outil de gestion du consentement | Gratuits, connus | Monétiser un scan cookies seul est voué à l'échec |
| **F. Suites SEO** | Semrush, Ahrefs, SE Ranking | Agences (standard de fait) | Abonnements établis, programmes partenaires agences | Audit de site inclus, données de mots-clés | Pas sur l'accessibilité, la conformité, la dette technique |
| **G. Assistants IA génériques** | Claude, ChatGPT, Le Chat (+ MCP) | Tout le monde, déjà en place | Abonnements par poste | Déjà adoptés (~34 % des agences ont intégré l'IA à l'échelle au T2 2026, d'après Promethean) | Aucune mesure déterministe ; pas de référentiel ; hallucinent les chiffres |

Non couverts par cette étude (à compléter) : notations cyber externes (security ratings), Ecoindex / outils
d'éco-conception, outils d'aide à la gestion de comptes pour ESN, Opquast (seule son identité est confirmée par la
recherche).

### 3.2 Les prix de référence de la prestation

| Prestation | Prix observé | Source / fiabilité |
|---|---|---|
| Audit RGAA d'un site courant | **2 000 – 20 000 € HT** selon les gabarits et l'échantillon | Plusieurs prestataires (intéressés) — ordre de grandeur |
| Audit complet (grille publiée) | à partir de 4 900 € ; diagnostic flash à 290 € | Une agence — un point de donnée |
| TJM d'un auditeur accessibilité expérimenté | **700 – 900 €/jour** | Article spécialisé — ordre de grandeur |

### 3.3 Où est la place libre

```
                     preuve vérifiable / réglementaire
                                 ▲
     D. Outils experts           │           ★ place libre :
     (Asqatasun, Tanaguru)       │      preuves + référentiels + chiffrage
                                 │      dans le catalogue de l'agence + local
 audit ──────────────────────────┼────────────────────────────► opportunité
 seul                            │                               commerciale
     A. Siteimprove / Silktide   │      B. SEOptimer, LeadPilot, AuditPitch
     (vendu au client final)     │      (rapide, IA, sans preuve)
                                 ▼
                       estimation / marketing
```

Les catégories B et G avancent vers le haut à droite (« preuves vérifiées » dans le discours de LeadPilot), mais
sans moteur déterministe ni référentiel. **La fenêtre est réelle mais pas éternelle** : l'avance est le moteur
de preuves (axe + sondes + fusion déterministe), pas l'idée.

## 4. Les calendriers réglementaires qui créent des budgets

| Texte | État au 2026-12-02 | Qui paie | Opportunité pour |
|---|---|---|---|
| **European Accessibility Act** | **En vigueur depuis le 28 juin 2025** (privé inclus). Exemption des services si **< 10 personnes et CA ou bilan ≤ 2 M€** ; sanction : contravention de 5e classe ; les 50 000 € souvent cités relèvent de l'art. 47-1 de la loi 2005-102, pas de l'EAA (**corrigé** d'après `docs/wayfinder/research/hc-04-eaa-aiact-cra.md`, à confirmer par un juriste) | E-commerce, banques, transport, services en ligne | Agences (mise en conformité, refonte), ESN (applications métier) |
| **NIS2 – loi « Résilience »** | **Adoptée en 1re lecture par l'Assemblée le 17 novembre 2026** (464 voix contre 64), CMP possible, **non promulguée** ; ≈ 15 000 entités visées, dont ≈ 1 500 collectivités ; la France a environ deux ans de retard sur la transposition | Entités essentielles et importantes, dont des PME | ESN (hygiène, durcissement, gouvernance) |
| **Cyber Resilience Act** | Obligations de **signalement en vigueur depuis le 11 septembre 2026** ; application complète (dont SBOM lisible par machine) le **11 décembre 2027** ; amendes de signalement jusqu'à 15 M€ ou 2,5 % du CA mondial | Fabricants et éditeurs de produits numériques | ESN qui éditent ou maintiennent du logiciel pour leurs clients |
| **Loi REEN / numérique responsable** | Stratégie numérique responsable exigée des communes de plus de 50 000 habitants ; **statut exact du RGESN non confirmé** par la recherche | Collectivités, acheteurs publics | Agences qui travaillent pour le public |

## 5. Confrontation avec nos propositions précédentes

| Ce qu'on avait proposé | Ce que la réalité business en dit | Ajustement |
|---|---|---|
| Couche « opportunités chiffrées » | Répond exactement au besoin n°1 (pipeline, marge) | **Garder, c'est le cœur** |
| Catalogue d'offres propre à l'agence | Le dirigeant de 2 à 5 personnes n'a pas le temps de le saisir | Fournir des **catalogues types par métier** (agence web, agence e-commerce, ESN TMA), modifiables ensuite |
| 17 domaines | Les marges sont meilleures quand l'agence **se spécialise** ; plusieurs domaines sont déjà gratuits ailleurs | **Réduire à 6–7 domaines** (§6.2) et aider l'agence à choisir ses 2–3 offres phares |
| Prospects d'abord (moteur d'urgence, données publiques) | La recommandation et les clients existants dominent l'acquisition | **Comptes existants d'abord** : vente additionnelle, veille continue revendue, renouvellement ; prospection en second |
| Client desktop + MCP | Cohérent avec l'adoption de l'IA, mais l'acheteur est un dirigeant ou un commercial, pas un développeur | Installation en un clic, **un seul livrable** utilisable en rendez-vous ; MCP en coulisses |
| Veille continue (I9) | Le récurrent est ce qui sauve la marge des agences et l'intercontrat des ESN | **Remonter en priorité** : c'est le modèle économique de l'agence, pas seulement une fonctionnalité |
| Benchmark concurrents (I8) | Argument fort en rendez-vous, peu coûteux | Garder en V2 |
| Remédiation de configuration et de dépendances (I10) | Transforme un constat en mission au forfait : exactement ce que cherchent les ESN | Remonter pour le segment ESN |

## 6. Positionnement proposé

### 6.1 Proposition de valeur par segment

| Segment | Douleur | Ce que l'outil apporte | Livrable |
|---|---|---|---|
| **S1 — Agence web / e-commerce, 3 à 30 personnes** | New business plus dur, production banalisée, budgets clients en baisse | Sur chaque client existant : constats prouvés → 3 opportunités chiffrées dans son catalogue ; une **veille mensuelle en marque blanche** qu'elle revend | Rapport de compte prêt pour le rendez-vous ; abonnement de veille revendu |
| **S2 — ESN de 50 à 500 personnes** | Intercontrat, TJM sous pression, besoin de forfait | Plans de compte argumentés par la conformité (EAA, NIS2, CRA) et l'obsolescence ; **missions forfaitisées** à staffer avec les consultants en intercontrat | Plan de compte, offres forfaitisées, SBOM et rapports d'obsolescence |
| **S3 — Cabinets spécialisés accessibilité** | Productivité des auditeurs | Le produit RGAA actuel | Grille, rapport, déclaration (existant) |

### 6.2 Domaines retenus après confrontation au marché

| Priorité | Domaine | Pourquoi | Construire ou intégrer |
|---|---|---|---|
| **1** | Accessibilité (RGAA / EAA) | Obligation en vigueur, prestation à 2–20 k€, notre moteur est déjà là | **Existant** |
| **1** | Veille continue + écarts | Revenu récurrent pour l'agence, run pour l'ESN | Construire (I9) |
| **1** | Obsolescence & hygiène de sécurité passive | Déclencheurs NIS2 / CRA, missions au forfait pour ESN | Construire (I1, I5, I6, I10) |
| **2** | Éco-conception | Acheteurs publics (REEN), cohérent avec le discours souverain | Construire (I1, I3) |
| **2** | Performance structurelle | Argument de soutien dans une refonte | Construire (I1) |
| **3** | SEO technique | Semrush / Ahrefs déjà installés dans les agences | **Intégrer** (importer leurs données, ne pas refaire) |
| **3** | Cookies & traceurs | Scans gratuits partout | **Signal seulement** (alimente les opportunités, pas un produit) |
| **3** | Technographie | BuiltWith / Wappalyzer | Détection minimale en interne pour les besoins de l'audit, pas de base de leads |
| **Hors périmètre** | UX, contenu, design system, martech, mobile | Banalisés par l'IA générique, ou trop coûteux | Plus tard, sur demande avérée |

### 6.3 Hypothèses de prix (à valider)

| Offre | Hypothèse | Ancrage |
|---|---|---|
| Gratuit | Existe déjà : palier gratuit avec la clé d'IA du client (#556) | Produit d'appel, comme les scans cookies |
| Agence | **~50–150 €/mois** + veille revendue par site client | Au-dessus de SEOptimer (29–59 $), justifié par la preuve et le chiffrage ; très loin de Siteimprove |
| ESN | **par commercial ou par portefeuille de comptes**, quelques centaines d'€/mois | Sous BuiltWith Team (995 $/mois) ; à rapporter à **une seule mission au forfait gagnée** (≥ 5–10 k€) |

Le seul argument de prix qui tienne pour ces acheteurs : **« une mission signée par trimestre rembourse l'outil
pour l'année »**. Le mesurer est l'objet du §7.

## 7. Plan de validation (avant de coder la couche opportunités)

1. **Entretiens** : 5 dirigeants d'agence (S1), 5 directeurs de BU ou commerciaux d'ESN (S2). Questions clés :
   d'où vient votre dernier client ? qu'est-ce que vous vendez en plus à un client existant ? combien payez-vous
   vos outils actuels ? que feriez-vous de vos consultants en intercontrat ?
2. **MVP « concierge »** : sur 3 portefeuilles réels (≈ 30 sites), produire **à la main** le rapport de compte
   avec ce qui existe déjà (audit RGAA + constats manuels d'obsolescence et de sécurité passive) et un catalogue type.
3. **Mesure** : nombre d'opportunités présentées, acceptées en rendez-vous, signées ; temps passé par rapport.
4. **Critère d'arrêt** : si moins d'une opportunité sur dix aboutit à un devis, la couche opportunités ne vaut pas
   d'être industrialisée ; on reste un outil d'audit RGAA pour spécialistes (S3).

## 8. Risques propres au marché

- **Banalisation par l'IA générique** : un dirigeant peut demander « audite ce site » à un assistant. Réponse : les
  preuves déterministes et la fusion qui interdit au LLM de contredire une mesure (`merge.rs`) ; il faut le montrer
  dans le livrable, pas seulement l'affirmer.
- **Concurrence des plateformes A** si elles ouvrent un canal agences : notre avantage est la souveraineté (local,
  BYOK) et le chiffrage dans le catalogue de l'agence.
- **Promesses de conformité** : les agences pourraient revendre un « 100 % conforme » automatique ; garde-fou déjà
  présent dans le produit (pas de déclaration sans audit complet, niveaux Automatique / Assisté / Irréductible).
- **Instabilité réglementaire** : NIS2 n'est pas promulguée ; le chiffrage doit citer l'état exact du texte et sa date.

## Sources

Marché ESN
- [Numeum — communiqué bilan 2025 et perspectives 2026](https://numeum.fr/wp-content/uploads/2025/12/Numeum_Communique-de-presse-S2-2025-2026.pdf)
- [Numeum — étude : le marché sort de la zone de turbulences](https://numeum.fr/etude-le-marche-du-numerique-francais-sort-de-la-zone-de-turbulences-mais-lattentisme-freine-encore-la-reprise/)
- [ChannelNews — Numeum table sur +3 % en 2026](https://www.channelnews.fr/numeum-table-sur-une-croissance-de-3-du-numerique-francais-en-2026-157738)
- [Le Monde Informatique — légère embellie fin 2025](https://www.lemondeinformatique.fr/actualites/lire-legere-embellie-pour-le-secteur-numerique-en-france-fin-2025-98855.html)
- [Go Live Software — intercontrat (étude Cobalt citée)](https://golivesoftware.co/blog/prestataire-informatique-intercontrat-cout)
- [La Fabrique du Net — grille des TJM ESN 2026](https://www.lafabriquedunet.fr/agences/pages/agences-esn-ssii/tarifs)
- [Blog du Modérateur — comment l'IA bouscule le modèle des ESN](https://www.blogdumoderateur.com/facturation-recrutements-comment-ia-bouscule-modele-esn/)
- [Philix — régie ou forfait, marges](https://philix.fr/regie-ou-forfait-quel-mode-de-facturation-choisir-pour-une-esn/)

Marché des agences
- [e-marketing.fr — 52 % des annonceurs prévoient une baisse de budget médias 2026](https://www.e-marketing.fr/agences-1089/budgets-2234/52-des-annonceurs-prevoient-une-baisse-de-leur-budget-medias-pour-2026-167081)
- [Benchmark-Agences — le marché des agences digitales en 2026](https://benchmark-agences.fr/marche-agences-digitales-france-bilan-2026/)
- [Briefia — 59 % des agences lancent de nouveaux produits IA](https://www.briefia.fr/article/ia-59-des-agences-lancent-de-nouveaux-produits)
- [Elmarq — agences et IA, recomposition du marché](https://elmarq.fr/journal/agences-communication-ia-2026-recomposition-marche-dependance)
- [J'ai un pote dans la com — panorama des professionnels du web 2024](https://jai-un-pote-dans-la.com/panorama-des-professionnels-du-web-2024-entre-dynamisme-et-defis/)
- [INSEE — programmation et conseil informatique](https://www.insee.fr/fr/statistiques/fichier/version-html/6038323/IP1890.pdf)
- [SparkToro — digital agency new business, referrals still rule](https://sparktoro.com/blog/digital-agency-new-business-still-a-concern-referrals-still-rule-for-lead-gen-and-are-sales-pipelines-finally-recovering/)
- [CallRail — 2026 Agency Marketing Outlook](https://cdn.mediavalet.com/usva/callrail/XgWRrshJhEWNQhju4is74g/GRI6z_RpNEOURtImvC_eQA/Original/CallRail_2026%20Agency%20Marketing%20Outlook%20Report.pdf)
- [Agility PR — RSW/US 2026 outlook](https://www.agilitypr.com/pr-agency-news/new-rsw-us-2026-outlook-report-finds-referrals-and-networking-losing-effectiveness-agencies-must-take-a-more-proactive-approach-to-new-business/)
- [MarketingProfs — new business outlook 2026](https://www.marketingprofs.com/charts/2026/56424/the-new-business-outlook-for-marketing-agencies)

Offres existantes
- [TestParty — Siteimprove pricing 2026 (estimations)](https://testparty.ai/blog/siteimprove-pricing)
- [Siteimprove — pricing](https://www.siteimprove.com/pricing)
- [Silktide — pricing](https://silktide.com/pricing)
- [a11yproof — Silktide pricing (estimation)](https://a11yproof.pages.dev/compare/pricing/silktide)
- [SEOptimer — pricing](https://seoptimer.com/pricing)
- [LeadPilot — AI agency software](https://www.leadpilotsoftware.com/tools/ai-agency-software)
- [AuditPitch — AI website audit](https://auditpitch.com/tools/ai-website-audit/)
- [Pitchsite.ai](https://www.pitchsite.ai/)
- [Wappalyzer — pricing](https://wappalyzer.com/pricing)
- [Rework — Wappalyzer vs BuiltWith 2026](https://resources.rework.com/tools/sales-intelligence/wappalyzer-vs-builtwith)
- [ADULLACT — présentation Asqatasun](https://adullact.org/images/sampledata/Services/Presentation-service-Asquatasun.pdf)
- [Access42 — certification audit RGAA](https://access42.net/uploads/2025/06/certification-access42-audit-rgaa.pdf)
- [Axeptio — cookie checker](https://www.axept.io/shake-cookie-checker)
- [La Fabrique du Net — comparatif outils cookies](https://www.lafabriquedunet.fr/logiciels/marketing-digital/cookies)

Prix des audits d'accessibilité
- [SK Web — prix d'un audit RGAA 2026](https://sk-web.fr/article/prix-audit-rgaa-2026)
- [Comparateur IA — audit RGAA : méthode, prix et IA](https://comparateur-ia.com/blog/audit-rgaa-methode-prix-ia/)
- [Kolonell — mise en conformité RGAA, prix 2026](https://kolonell.com/fr/blog/mise-en-conformite-rgaa-accessibilite-site-prix-2026)

Réglementation
- [Norton Rose Fulbright — EAA](https://connections.nortonrosefulbright.com/post/102mmcn/european-accessibility-act-not-a-nice-to-have-anymore)
- [Leto — NIS2 : l'Assemblée adopte la loi Résilience (17 novembre 2026)](https://www.leto.legal/news/nis-2-loi-resilience-adoptee-assemblee-464-voix-17-novembre-2026)
- [Journal du Net — NIS2 : l'Assemblée adopte la transposition](https://www.journaldunet.com/cybersecurite/1557881-nis2-l-assemblee-adopte-enfin-la-transposition-et-la-reecrit-contre-l-avis-du-gouvernement/)
- [Forvis Mazars — NIS2 en France](https://www.forvismazars.com/fr/fr/insights/publications-et-evenements/avis-d-experts/avis-d-expert-nis2-en-france)
- [Commission européenne — mise en œuvre du Cyber Resilience Act](https://digital-strategy.ec.europa.eu/en/factpages/cyber-resilience-act-implementation)
- [Freshfields — CRA, obligations de signalement au 11 septembre 2026](https://www.freshfields.com/en/our-thinking/blogs/technology-quotient/cyber-resilience-act-reporting-obligations-take-effect-on-11-september-2026-102nzmk)
- [Acteurs publics — collectivités et numérique durable](https://acteurspublics.fr/articles/les-collectivites-face-au-defi-de-la-mise-en-oeuvre-de-la-reglementation-numerique-durable-un-livre-blanc-pour-aider-les-collectivites-a-structurer-leurs-politiques-de-numerique-durable/)
