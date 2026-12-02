# Recommandations élargies : couvrir les métiers des agences digitales

> Statut : recommandations (2026-12-02), quatrième volet après
> [socle-audits-metiers-agences-esn.md](socle-audits-metiers-agences-esn.md),
> [domaines-cibles-et-ameliorations.md](domaines-cibles-et-ameliorations.md) et
> [etude-existant-offres-agences-esn.md](etude-existant-offres-agences-esn.md).
> Les volets précédents partaient de la **technique** (ce que le moteur sait mesurer). Celui-ci part des **métiers**
> d'une agence et se demande, pour chacun : qu'est-ce qu'on peut observer chez le client, quelle mission ça déclenche,
> et comment l'IA déplace la valeur de ce métier. Les identifiants I1…I13 renvoient aux améliorations du volet 2.
> **Vocabulaire** : volet d'analyse antérieur aux termes de `GLOSSARY.md` (section « Comptes clients des agences »). Lire « constat » comme *verdict* (machine) ou *décision de revue* (humain), « compte » comme *compte client*. Le document normatif est le [PRD Holo Compte](PRD-holo-compte-agences-esn.md).

## 1. Sept recommandations transverses

| # | Recommandation | Pourquoi |
|---|---|---|
| **R1** | **Organiser le produit autour du compte client, pas de l'audit.** L'objet central est « le client X et ses actifs » ; les audits en sont des vues. | La recommandation et les clients existants font l'essentiel du chiffre d'affaires des agences (volet 3, §2.2). |
| **R2** | **Toute offre a une version récurrente.** Chaque domaine d'audit se décline en veille mensuelle avec rapport de preuves, que l'agence revend dans son contrat de maintenance. | Le récurrent protège la marge face à la baisse des budgets et à la banalisation de la production. |
| **R3** | **Deux niveaux d'accès, strictement séparés.** *Prospect* : observation passive de ce qui est public. *Client sous mandat* : connecteurs autorisés par le client (statistiques, Search Console, comptes publicitaires, CRM), parcours avec comptes de test, envoi de formulaires. | C'est ce qui détermine jusqu'où on peut aller par métier, et c'est la frontière légale (volet 1, §8). |
| **R4** | **Intégrer plutôt que refaire.** Les outils des métiers existent déjà (suites SEO, outils social media, CMP, CRM). On se branche dessus par leurs API officielles ou leurs serveurs MCP quand ils existent, et on apporte ce qu'ils n'ont pas : la preuve, la conformité, le chiffrage. | Refaire Semrush ou un outil de social listening est perdu d'avance (volet 3, §3). |
| **R5** | **Aider l'agence à se spécialiser.** À partir des constats sur tout son portefeuille, l'outil suggère ses 2–3 offres phares (« 60 % de vos clients e-commerce ne respectent pas l'EAA »). | Les agences qui réduisent leur catalogue ont de meilleures marges (Promethean, volet 3). |
| **R6** | **Repositionner chaque métier de la production vers la preuve, la gouvernance et la mesure.** | C'est là que l'IA générique ne remplace pas l'agence (§3). |
| **R7** | **Montrer la preuve dans le livrable client** (capture, élément en cause, empreinte, date), pas seulement un score. | C'est notre seule différence nette avec les outils d'audit par IA (volet 3, §3.3). |

## 2. Métier par métier

Pour chaque métier : ce qui est **observable sans mandat** (prospect), ce qui demande **un mandat** (client), les
**briques** existantes ou à construire, les **missions déclenchées**, et le **déplacement de valeur** dû à l'IA.

### 2.1 Création et refonte de sites, e-commerce

- **Observable sans mandat** : CMS et versions exposées, bibliothèques servies (I1), poids et nombre de requêtes,
  accessibilité (existant), affichage mobile (C3), données structurées produit, prestataire de paiement visible dans le tunnel public.
- **Avec mandat** : tunnel d'achat complet rejoué avec compte de test (I4), back-office, dépôt de code (I6).
- **Missions** : refonte, migration de plateforme, **mise en conformité EAA du tunnel** (le commerce en ligne est
  explicitement visé), optimisation de performance, TMA.
- **Déplacement de valeur** : les sites simples se génèrent avec l'IA ; la valeur reste sur les plateformes complexes,
  les intégrations, la conformité et le run.
- **Priorité : haute.** C'est le cœur de revenu des agences web et notre socle le couvre déjà en grande partie.

### 2.2 SEO → visibilité dans les moteurs de réponse IA

- **Contexte vérifié** : les résumés IA de Google réduisent le taux de clic en première position de **58 %**
  (Ahrefs, déc. 2025) ; selon Pew, les internautes cliquent sur 8 % des résultats quand un résumé IA s'affiche, contre
  15 % sans. Le marché de l'« optimisation pour moteurs génératifs » (GEO) est déjà saturé d'agences (900+ sur Clutch)
  et de promesses invérifiables.
- **Ce qu'on peut mesurer de façon factuelle (et que peu de gens mesurent)** :
  1. **Contenu invisible sans JavaScript** : d'après l'étude Vercel/MERJ, les robots de GPTBot, ClaudeBot et
     PerplexityBot n'exécutent pas le JavaScript. Le moteur dispose des deux vues : HTML brut (crawler `rgaa-spider`, aujourd'hui tronqué à
     50 000 octets, cf. §6) et page rendue (Obscura). **Leur différence = ce que ces robots ne voient pas.** Mesure déterministe, rare sur le marché.
  2. **Robots IA autorisés ou bloqués** dans `robots.txt` (l'analyse de `robots.txt` existe déjà dans
     `sitemap_links.rs`).
  3. Données structurées, hiérarchie des titres (`rgaa-analysis-layout`), langue déclarée (`rgaa-analysis-lang`),
     transcriptions des vidéos (§2.9).
- **À ne pas promettre** : un « score de visibilité IA » ou des positions dans les réponses des assistants ; ce n'est
  ni stable ni vérifiable.
- **Avec mandat** : Search Console du client (API officielle) pour croiser pages vues par Google et constats.
- **Missions** : rendu côté serveur des contenus clés, structuration éditoriale, données structurées, refonte SEO.
- **Priorité : haute**, sur le seul périmètre factuel ci-dessus. Le reste du SEO s'intègre (R4).

### 2.3 Achat média (SEA, social ads)

- **Observable sans mandat** : la **qualité des pages d'atterrissage** (performance, accessibilité, consentement,
  balises de suivi présentes et déclenchées au bon moment, I1 + I4) ; l'activité publicitaire via la bibliothèque
  publicitaire de Meta (API réservée aux applications vérifiées ; dans l'UE, publicités commerciales sans dépenses ni
  portée). Google n'offre **pas d'API officielle** pour son centre de transparence publicitaire : hors périmètre.
- **Avec mandat** : comptes publicitaires du client via API officielles.
- **Missions** : optimisation des pages d'atterrissage, **intégrité de la mesure** (conversions perdues par un
  consentement mal câblé), passage au suivi côté serveur.
- **Déplacement de valeur** : l'achat s'automatise (campagnes pilotées par les régies) ; la valeur se déplace vers la
  création et **la fiabilité de la mesure**. C'est ce dernier point que nous savons prouver.
- **Priorité : moyenne.** On audite ce qui entoure la campagne, pas la campagne.

### 2.4 Social media et brand content

- **Observable sans mandat** : très peu, et les conditions d'utilisation des plateformes interdisent largement le
  scraping. Côté site : balises de partage (Open Graph), aperçus, cohérence des liens vers les réseaux.
- **Avec mandat** : exports ou API officielles des comptes du client.
- **Recommandation** : **ne pas construire d'analytics social** (marché couvert). Se limiter aux balises de partage
  et à la cohérence de marque (§2.5).
- **Priorité : basse.**

### 2.5 Identité de marque, design, UX/UI

- **Observable sans mandat** : la **dette de design system**, mesurable de façon déterministe à partir des styles
  calculés (C1) : nombre de couleurs, polices, tailles, rayons, variantes de boutons réellement utilisés, à l'échelle du
  site (C6, détection d'éléments transverses) ; écarts entre les sites d'une même marque (I8) ; contrastes (existant) ;
  logos et visuels (CLIP).
- **Avec mandat** : parcours clés rejoués (I4) pour l'UX.
- **Missions** : création ou rationalisation de design system, harmonisation multi-sites, refonte UI accessible.
- **Déplacement de valeur** : l'IA produit des maquettes ; la valeur passe aux **systèmes** et à leur gouvernance.
- **Priorité : moyenne-haute.** Mesure originale, très parlante en rendez-vous (« votre site utilise 47 nuances de bleu »).

### 2.6 CRM, e-mailing, marketing automation

- **Contexte vérifié** : Gmail, Yahoo puis Microsoft imposent SPF, DKIM et DMARC aux gros expéditeurs ; les envois non
  conformes sont **rejetés** (erreurs 550), avec un durcissement de Gmail annoncé à partir de novembre 2025 et une
  application par Microsoft en 2025 (dates variables selon les sources).
- **Observable sans mandat** : enregistrements DNS SPF/DKIM/DMARC et MX (I5), outil de marketing automation détecté
  par ses scripts (I1), formulaires présents (sans les envoyer).
- **Avec mandat** : envoi de formulaires de test, intégration CRM, connecteurs officiels.
- **Missions** : **mise en conformité de la délivrabilité** (douleur immédiate et mesurable : des e-mails perdus),
  intégration CRM, scénarios d'automatisation.
- **Priorité : haute.** Peu coûteux à construire (I5), preuve déterministe, mission courte et facile à vendre.

### 2.7 Data, analytics, plan de taggage

- **Observable sans mandat** : balises présentes, doublons, déclenchement **avant ou après consentement** (I1 + I4),
  envoi de données vers des tiers hors UE (lien avec §2.12).
- **Avec mandat** : propriété d'analytics du client (API officielle), comparaison entre ce qui est déclaré et ce qui
  part réellement sur le réseau.
- **Missions** : refonte du plan de taggage, suivi côté serveur, conformité consentement, tableaux de bord fiables.
- **Priorité : haute.** C'est le croisement de la mesure (§2.3) et de la conformité (traceurs).

### 2.8 Optimisation de la conversion (CRO)

- **Avec mandat uniquement** pour l'essentiel : parcours rejoués (I4), formulaires, tunnel.
- **Observable sans mandat** : performance et accessibilité des pages clés, erreurs visibles, comportements intrusifs
  (popups, redirections : sondes existantes).
- **Missions** : refonte de tunnel, tests, formulaires accessibles.
- **Priorité : moyenne.** Domaine « Assisté » : crédible seulement avec calibration (I12).

### 2.9 Vidéo, podcast, production audiovisuelle

- **Observable sans mandat** : vidéos présentes sur le site, sous-titres, transcriptions, audiodescription
  (`rgaa-analysis-media` : transcription automatique, détection de voix, analyse des sous-titres).
- **Missions** : sous-titrage, transcription, audiodescription. Triple argument : **accessibilité** (EAA),
  **audience** (vidéos regardées sans le son), **visibilité IA** (le texte d'une transcription est lisible par les
  robots, la vidéo non).
- **Priorité : haute** pour les agences qui produisent de la vidéo. La brique existe.

### 2.10 Contenu éditorial et rédaction

- **Observable sans mandat** : pages obsolètes, contenus dupliqués (`similarite.rs`), lisibilité, cohérence
  linguistique (`rgaa-analysis-lang`), documents PDF liés (I7).
- **Missions** : élagage et refonte éditoriale, FALC, traduction, structuration pour la visibilité IA (§2.2).
- **Déplacement de valeur** : la rédaction se banalise ; la valeur passe à la **stratégie, l'élagage et la
  gouvernance** du contenu.
- **Priorité : moyenne.**

### 2.11 Intégration d'IA et d'agents chez les clients (métier émergent)

- **Contexte vérifié** : l'obligation d'informer l'utilisateur qu'il échange avec une IA (AI Act, art. 50(1)) **s'applique
  depuis le 2 août 2026** ; le report de l'omnibus numérique ne touche que le marquage des contenus générés ; amendes
  jusqu'à 15 M€ ou 3 % du CA mondial.
- **Observable sans mandat** : présence d'un assistant conversationnel, son prestataire (domaine tiers, I1), la
  mention « vous parlez à une IA » visible, l'accessibilité du widget (existant), les flux de données vers des tiers.
- **Avec mandat** : scénarios de conversation rejoués (I4) pour vérifier les mentions et les comportements.
- **Missions** : **audit des assistants IA déployés** (transparence, accessibilité, RGPD), intégration d'agents.
  Notre produit étant lui-même un système d'agents avec MCP, l'agence peut aussi revendre ce savoir-faire.
- **Priorité : haute.** Obligation récente, peu d'offres d'audit structurées, notre socle s'y prête.

### 2.12 Hébergement, maintenance, TMA (le run)

- **Observable sans mandat** : certificat TLS et date d'expiration, en-têtes de sécurité, versions de CMS et
  d'extensions exposées, hébergeur et pays (I5), disponibilité.
- **Avec mandat** : dépôt (I6), mises à jour, sauvegardes déclarées.
- **Missions** : **contrat de maintenance prouvée** (rapport mensuel de veille, I9), mises à jour, durcissement.
- **Priorité : très haute.** C'est le revenu récurrent de l'agence ; notre veille en est le livrable.

### 2.13 Réponse aux marchés publics

- **Besoin** : les acheteurs publics exigent RGAA, déclarations, de plus en plus d'éco-conception et de souveraineté.
- **Ce que l'outil apporte** : un **dossier de preuves** réutilisable dans le mémoire technique (audit, déclaration,
  rapport d'éco-conception, hébergement), produit sur les références de l'agence.
- **Priorité : moyenne-haute** pour les agences qui travaillent pour le public.

### 2.14 Formation et conseil

- **Ce que l'outil apporte** : supports de formation construits sur les **constats réels** du client (ses propres
  erreurs, pas des exemples génériques).
- **Priorité : basse** comme produit, mais bon complément de chaque mission.

## 3. Synthèse : où la valeur se déplace et où on se place

| Métier | Ce que l'IA banalise | Où reste la valeur | Notre rôle |
|---|---|---|---|
| Sites, e-commerce | Sites simples | Plateformes, intégrations, conformité, run | Preuves de conformité, obsolescence, veille |
| SEO | Rédaction, optimisations de base | Accessibilité du contenu aux robots, structure, autorité | Mesure HTML brut / rendu, robots IA, données structurées |
| Achat média | Pilotage des enchères | Création, fiabilité de la mesure | Intégrité du suivi et des pages d'atterrissage |
| Design, UX | Maquettes | Systèmes, gouvernance | Dette de design system mesurée |
| CRM, e-mailing | Rédaction des e-mails | Délivrabilité, intégration | Identité de domaine (SPF/DKIM/DMARC) |
| Data | Rapports | Fiabilité, conformité | Traceurs avant / après consentement |
| Vidéo | Montage, sous-titres bruts | Qualité, accessibilité, diffusion | Contrôle des sous-titres et transcriptions |
| Contenu | Rédaction | Stratégie, élagage | Obsolescence, doublons, lisibilité |
| Intégration IA | — (métier nouveau) | Conformité, intégration sûre | Audit des assistants déployés (AI Act) |
| Run | Surveillance basique | Engagement, preuve | Veille avec preuves mensuelles |

## 4. Priorités consolidées pour le produit

| Rang | Métier servi | Briques | Pourquoi maintenant |
|---|---|---|---|
| 1 | **Run / maintenance prouvée** | I9, I5, I1 | Revenu récurrent ; démontre la valeur chaque mois |
| 1 | **Sites et e-commerce (conformité EAA, obsolescence)** | existant + I1 | Obligation en vigueur, cœur de métier |
| 2 | **CRM / délivrabilité** | I5 | Douleur immédiate, construction légère |
| 2 | **Data / traceurs / mesure** | I1, I4 | Croise conformité et performance média |
| 2 | **Intégration IA (audit d'assistants)** | I1, I4, existant | Obligation en vigueur depuis août 2026, offre rare |
| 3 | **SEO factuel pour les moteurs IA** | crawler + Obscura (différence brut/rendu), robots | Mesure rare et déterministe dans un marché de promesses |
| 3 | **Vidéo** | existant | Brique prête, triple argument |
| 4 | **Design system** | C1, C6, I8 | Très parlant en rendez-vous, plus long à productiser |
| 5 | Contenu, CRO, marchés publics, formation | I7, I12 | Après calibration ou sur demande |
| — | Social media, analytics social, achat média en profondeur | — | Intégrer (R4), ne pas construire |

## 5. Catalogues types à livrer avec l'outil (R5)

Offres présentées comme **gabarits** que l'agence modifie (unités en jours ou au forfait, prix laissés à l'agence) :

1. Contrat de **maintenance prouvée** (veille mensuelle multi-domaines, rapport de preuves).
2. **Mise en conformité EAA** d'un site e-commerce (audit, correctifs, déclaration, recette).
3. **Audit délivrabilité et identité de domaine** (SPF, DKIM, DMARC, MX, correctifs).
4. **Audit mesure et consentement** (traceurs avant/après consentement, plan de taggage, passage côté serveur).
5. **Audit des assistants IA déployés** (transparence AI Act, accessibilité, flux de données).
6. **Diagnostic de lisibilité pour les moteurs IA** (contenu invisible sans JavaScript, robots, données structurées).
7. **Pack sous-titrage et transcription**.
8. **Rationalisation de design system**.
9. **Dossier de preuves pour appel d'offres public**.

## 6. Points à vérifier avant d'engager le développement

- **Vérifié** : `rgaa-spider` récupère bien le HTML brut par HTTP (`spider_tool.rs`, `page.get_html()`), mais le
  **tronque à 50 000 octets** (`HTML_TRUNCATE_LEN`). Pour la comparaison brut / rendu du §2.2, il faut lever ou
  relever cette limite pour cet usage, sinon le bas des pages longues sera compté à tort comme « invisible ».
- Conditions exactes de l'API de la bibliothèque publicitaire de Meta pour un usage commercial — sources secondaires
  seulement.
- Dates exactes d'application des règles d'expéditeurs (Microsoft, Yahoo) — sources contradictoires.
- Disponibilité de serveurs MCP officiels pour Search Console, Google Analytics, HubSpot et les CMP — non vérifiée.

## Sources

- [Ahrefs — AI Overviews Reduce Clicks by 58%](https://ahrefs.com/blog/ai-overviews-reduce-clicks-update)
- [Search Engine Journal — impact des AI Overviews sur les éditeurs (étude Pew citée)](https://www.searchenginejournal.com/google-ai-overviews-impact-on-publishers-how-to-adapt-into-2026/556843/)
- [Seer Interactive — AIO impact on Google CTR, 2026](https://seerinteractive.com/insights/aio-impact-on-google-ctr-2026-update)
- [Clutch — agences GEO](https://clutch.co/seo-firms/generative-engine-optimization)
- [Vercel — The rise of the AI crawler (étude Vercel/MERJ)](https://vercel.com/blog/the-rise-of-the-ai-crawler)
- [Search Engine Land — liens et pages en JavaScript invisibles pour la recherche IA](https://searchengineland.com/javascript-links-pages-invisible-ai-search-485228)
- [adlibrary.com — ce que permettent les répertoires publicitaires DSA](https://adlibrary.com/posts/eu-dsa-ad-repositories-developers)
- [ShortsIntel — guide de l'API Meta Ad Library](https://www.shortsintel.com/guides/meta-ad-library-api)
- [Lewis Silkin — l'UE relève le niveau de transparence publicitaire](https://www.lewissilkin.com/en/insights/2026/01/23/the-eu-raises-the-bar-on-ad-transparency-102mdvw)
- [Red Sift — exigences des gros expéditeurs d'e-mails](https://redsift.com/guides/bulk-email-sender-requirements)
- [Proofpoint — durcissement de l'authentification chez Google](https://www.proofpoint.com/us/blog/email-and-cloud-threats/clock-ticking-stricter-email-authentication-enforcements-google-start)
- [Valimail — exigences Microsoft, Google, Apple, Yahoo](https://www.valimail.com/?p=10571)
- [Goodwin — les obligations de transparence de l'AI Act sont en vigueur](https://www.goodwinlaw.com/en/insights/publications/2026/08/alerts-technology-dpc-eu-ai-act-transparency-obligations-now-in-force)
- [CMS — accord politique sur l'omnibus numérique IA](https://cms.law/en/esp/legal-updates/eu-ai-act-developments-key-political-agreement-on-the-digital-omnibus-on-ai-implementation-timeline-and-transparency-consultation)
- [Morgan Lewis — ce qui est entré en vigueur le 2 août](https://www.morganlewis.com/ru/blogs/sourcingatmorganlewis/2026/08/eu-ai-acts-transparency-rules-what-went-into-effect-on-2-august)
- [Modèles de business plan — étude Promethean citée (marges, spécialisation)](https://modelesdebusinessplan.com/blogs/infos/agence-marketing-la-plus-rentable)
