# Connecteurs sous mandat : serveurs MCP officiels et API officielles

Recherche du 2026-12-02. Ticket : `tickets/hc-05-research-connecteurs-et-api-tierces.md`. Exigences visées : F-DIST-5 et F-CPT-6 du PRD `docs/strategy/PRD-holo-compte-agences-esn.md`.

## Limite de méthode

Sources primaires uniquement : documentation développeur, conditions des éditeurs, dépôts GitHub des organisations des éditeurs. Toutes les pages ont été consultées le 2026-12-02. Quand une page porte sa propre date, elle est indiquée. Deux pages n'ont pas pu être lues :

- `facebook.com/ads/library/api` (HTTP 403) : les étapes d'accès à l'Ad Library API (confirmation d'identité) et ses conditions propres ne sont donc **pas vérifiées** ;
- la FAQ Google qui classe les scopes en « sensibles » ou « restreints » : la classification de `webmasters.readonly` et de `analytics.readonly` n'est **pas vérifiée**.

Les sources [3], [7], [10], [27] et [30] ont été relevées via les extraits de recherche des pages officielles, sans lecture intégrale. Ce qui suit ne vaut pas avis juridique.

## 1. Synthèse

| Cible | Serveur MCP officiel ? | Voie recommandée |
|---|---|---|
| Google Search Console | **Non.** Aucun serveur dans la liste Google des serveurs MCP distants, aucun dépôt d'une organisation Google. Tous les serveurs trouvés sont communautaires. | Search Console API, OAuth avec le scope `webmasters.readonly` |
| GA4 | **Oui**, en local : `googleanalytics/google-analytics-mcp`, référencé par developers.google.com. Pas de serveur distant hébergé par Google. | Data API v1 et Admin API appelées directement, scope `analytics.readonly`. Le serveur MCP sert de référence. |
| HubSpot | **Oui**, distant : `https://mcp.hubspot.com`, disponible pour tous les comptes depuis le 2026-04-13. Il exige un utilisateur connecté. | API REST via une app OAuth publique, scopes `*.read` |
| Pipedrive | **Oui**, distant, annoncé le 2026-06-30 par Pipedrive (OAuth, tous les plans). | API REST via une app OAuth, scopes `*:read` |
| Salesforce (mention) | **Oui** : les Hosted MCP Servers, disponibles depuis le 2026-04-29 pour l'édition Enterprise et au-delà. | Non étudié en détail |
| Meta Ad Library | **Non** pour l'Ad Library. Le serveur officiel Meta Ads (`mcp.facebook.com/ads`) gère les comptes publicitaires et n'a pas d'outil Ad Library dans sa documentation. | Graph API `/ads_archive` avec le jeton **de notre propre compte** : aucun mandat client n'est nécessaire, les données sont publiques. |

## 2. Google Search Console

| Point | Fait | Source |
|---|---|---|
| MCP officiel | Aucun. La page Google Cloud « Supported products » liste 87 produits avec serveur MCP distant, sans Search Console, Analytics ni Ads. Les dépôts trouvés (surendranb, aminforou, sarahpark…) sont communautaires. | [1], recherche GitHub |
| API | Search Console API (searchanalytics, sitemaps, URL Inspection, sites) | [2] |
| Auth | OAuth 2.0 obligatoire : « No other authorization protocols are supported ». Scopes `webmasters.readonly` (lecture seule) et `webmasters` (lecture-écriture). La doc précise : « All requests … must be authorized by an authenticated user ». | [2] |
| Compte de service | La doc de l'API ne le décrit pas. La doc Indexing API (autre API) explique comment ajouter un compte de service comme propriétaire délégué d'une propriété Search Console. Pour l'API Search Console : **à tester** (ajouter le compte de service comme utilisateur de la propriété). | [3] |
| Quotas Search Analytics | 1 200 requêtes/min par site, 1 200 requêtes/min par utilisateur, 40 000 requêtes/min et 30 000 000 requêtes/jour par projet. S'y ajoute un quota de « charge » mesuré par tranches de 10 min et de 1 jour, sans valeur chiffrée. | [4] |
| Quotas URL Inspection | 2 000 requêtes/jour et 600 requêtes/min par site ; 10 000 000 requêtes/jour et 15 000 requêtes/min par projet | [4] |
| Autres ressources | 20 requêtes/s et 200 requêtes/min par utilisateur ; 100 000 000 requêtes/jour par projet | [4] |
| Usage commercial | Les conditions générales des API Google (modifiées le 2021-11-09) l'autorisent sous conditions : respecter les quotas sans les contourner, publier une politique de confidentialité, ne pas exposer à des tiers le contenu non public d'un utilisateur sans son consentement explicite (opt-in), pas de sous-licence de l'API, pas de copie permanente du contenu ni de cache au-delà de ce que permettent les en-têtes. | [5] |
| Données utilisateur | La politique Google sur les données utilisateur impose l'usage limité (*Limited Use*) aux fonctions visibles par l'utilisateur, interdit le transfert ou la vente des données et limite la lecture par des humains. Les scopes sensibles ou restreints exigent une vérification de l'app ; selon l'API et le volume, un audit de sécurité annuel par un tiers désigné par Google peut s'y ajouter. | [6], [7] |

## 3. Google Analytics 4 (Data API et Admin API)

| Point | Fait | Source |
|---|---|---|
| MCP officiel | `github.com/googleanalytics/google-analytics-mcp` (Apache-2.0, paquet PyPI `analytics-mcp`). La page developers.google.com/analytics/devguides/MCP le présente comme un serveur **local**, en **lecture seule**, authentifié par les identifiants par défaut de l'application (ADC). Le README du dépôt, plus récent, ajoute des outils d'écriture derrière `--allow-write` et un mode HTTP multi-tenant : l'utilisateur final s'y connecte en OAuth et un jeton Bearer Google est exigé à chaque requête. Le dépôt n'affiche pas de release. | [8], [9] |
| Auth | Scope de lecture `https://www.googleapis.com/auth/analytics.readonly` et scope d'écriture `analytics.edit`. Un compte utilisateur ou un compte de service convient, avec au moins le rôle Lecteur sur la propriété. Le compte de service est ajouté par e-mail dans la gestion des accès GA. | [8], [9], [10] |
| Quotas Data API, propriété standard | Par propriété : 200 000 jetons/jour et 40 000 jetons/heure. Par projet et par propriété : 14 000 jetons/heure. 10 requêtes simultanées par propriété ; 10 erreurs serveur par projet et par propriété et par heure ; 120 requêtes potentiellement soumises à seuil par propriété et par heure. Avec Analytics 360, ces quotas sont multipliés par 10 (50 requêtes simultanées). Remise à zéro à minuit, heure du Pacifique. | [11] |
| Quotas Admin API | 1 200 requêtes/min ; 600 requêtes/min par utilisateur ; 600 écritures/min ; 180 écritures/min par utilisateur. Ces limites s'ajoutent aux limites communes des API Analytics. | [12] |
| Point clé pour nous | Le quota de **14 000 jetons/heure par projet et par propriété** limite une veille nocturne sur beaucoup de propriétés. Comme le quota est compté par propriété, 30 comptes clients ne se partagent pas un même budget. | [11] |
| Usage commercial | Mêmes conditions API Google et même politique sur les données utilisateur que Search Console. | [5], [6] |

## 4. CRM : HubSpot (et Pipedrive)

### HubSpot

| Point | Fait | Source |
|---|---|---|
| MCP officiel | `https://mcp.hubspot.com`, en GA « pour tous les comptes HubSpot » (changelog du 2026-04-13, mis à jour le 2026-04-15). Il propose la lecture et l'écriture (création et modification de contacts, entreprises, affaires, tickets, activités). Auth OAuth 2.1 avec PKCE obligatoire, via une « MCP Auth App ». Les requêtes agissent avec les droits de l'utilisateur connecté. | [13], [14] |
| Limite du MCP | Il « isn't designed for integrations that run without a signed-in user ». Pour un usage sans utilisateur présent, HubSpot renvoie vers l'API REST (clé de service ou jeton d'app). Si l'option *Sensitive Data* est active, les conversations ou activités sont bloquées via le MCP, mais pas via l'API REST. | [14], [13] |
| API | API CRM REST. Scopes de lecture : `crm.objects.contacts.read`, `crm.objects.companies.read`, `crm.objects.deals.read`. Des scopes optionnels (`optional_scope`) existent pour les apps OAuth. | [15] |
| Quotas | App OAuth distribuée publiquement : **110 requêtes par 10 s et par compte installé** (hors API Search). Apps privées : de 100 à 190 requêtes par 10 s ; de 250 000 à 1 000 000 requêtes/jour par compte selon l'offre. API Search : limite propre. | [16] |
| Conditions | Developer Terms mises à jour le **2026-05-04**, en vigueur le même jour. Elles interdisent d'utiliser les données obtenues via les API pour entraîner, affiner ou améliorer des modèles d'IA ou de ML, avec une exception pour les usages légitimes limités à un seul client. Les membres du Technology Partner Program en règle sont exemptés. Les mêmes conditions s'appliquent aux fonctions agentiques, y compris l'accès MCP. Les données appartiennent au client, pas à HubSpot ni au développeur. | [17] |

### Pipedrive

| Point | Fait | Source |
|---|---|---|
| MCP officiel | Serveur MCP natif annoncé par Pipedrive le 2026-06-30. Connexion OAuth, disponible sur tous les plans, lecture et écriture, permissions de l'utilisateur respectées, actions inscrites dans les journaux de modifications. L'URL `mcp.pipedrive.ai/mcp` n'apparaît que sur des sites tiers : non vérifiée. | [18] |
| Auth API | App OAuth. Scopes de lecture : `deals:read`, `contacts:read`, `activities:read`, `leads:read`, etc. L'utilisateur accepte ou refuse l'ensemble des scopes, d'un bloc. | [19] |
| Quotas | Budget journalier en jetons : 30 000 × multiplicateur de l'offre (Lite 1, Growth 2, Premium 5, Ultimate 7) × nombre de sièges. Ce budget est commun aux jetons API et OAuth de toute l'entreprise. Pics par fenêtre de 2 s : de 80 à 480 requêtes pour une app OAuth. Recherche : 10 requêtes par 2 s. Page mise à jour le 2026-09-17. | [20] |
| Conditions | Conditions développeur de Pipedrive non lues : **à vérifier**. | — |

## 5. Bibliothèque publicitaire de Meta (Ad Library API)

| Point | Fait | Source |
|---|---|---|
| MCP officiel | Aucun pour l'Ad Library. Le serveur officiel Meta Ads (`mcp.facebook.com/ads`, billet du 2026-07-16 mis à jour le 2026-09-22) couvre le reporting, la création et la gestion des publicités, les catalogues, les signaux, l'aide, les tests et les journaux. Ses catégories documentées ne contiennent pas d'outil `ads_archive`. Les serveurs « Ad Library MCP » trouvés sont communautaires. | [21], [22] |
| API | Graph API `GET /ads_archive`, en lecture seule. Paramètres : `ad_type` (`ALL` par défaut, `POLITICAL_AND_ISSUE_ADS`, `EMPLOYMENT_ADS`, `HOUSING_ADS`, `FINANCIAL_PRODUCTS_AND_SERVICES_ADS`), `ad_reached_countries`, `search_page_ids` (10 au plus), recherche limitée à 100 caractères, `ad_active_status`, dates de diffusion. | [23] |
| Couverture | « Ads that did not reach any location in the EU will only return if they are about social issues, elections or politics. » Autrement dit : **toutes les pubs diffusées dans l'UE** et, hors UE, **seulement les pubs politiques ou sur des sujets de société**. | [23] |
| Champs propres à l'UE | `eu_total_reach` et `beneficiary_payers` : « Available only for ads delivered to the EU ». Ciblage (âge, genre, lieux) et répartition de la couverture : disponibles pour l'UE et le Royaume-Uni, et pour les pubs politiques au Brésil. Dépenses, impressions et démographie : seulement pour les pubs politiques. | [24] |
| DSA | Annonce Meta du 2023-08-22 : la bibliothèque affiche et archive « all ads that target people in the EU », conservées un an. La page outils de transparency.meta.com indique : pubs UE archivées un an après leur dernière impression, pubs politiques conservées 7 ans. Pays couverts : l'UE et ses territoires associés, sans liste détaillée par pays sur ces pages. | [25], [26] |
| Pubs politiques dans l'UE | Depuis le **2025-10-06 à 18 h (CET)**, Meta ne diffuse plus de pubs politiques, électorales ou sur des sujets de société dans l'UE et ses territoires associés, en réponse au règlement TTPA. Pour l'UE, la bibliothèque ne reçoit donc plus de nouvelles pubs politiques ; les pubs commerciales y restent. | [27], [28] |
| Auth | Jeton d'accès OAuth (erreur 190 si invalide). La confirmation d'identité préalable sur `facebook.com/ads/library/api` n'a **pas été vérifiée** (403). | [23] |
| Quotas | Erreur 613 en cas de dépassement, sans valeur publiée pour `/ads_archive`. Les appels faits avec un jeton utilisateur relèvent des limites de plateforme par utilisateur, dont le compteur n'est pas communiqué. | [23], [29] |
| Usage commercial | Conditions propres à l'Ad Library API **non lues** (page en 403). La page transparency.meta.com parle d'« Authorized users » sans les définir. **À vérifier avant tout usage commercial.** | [26] |

## 6. Risques juridiques ou contractuels

1. **Vérification Google de l'app OAuth.** Il faut vérifier l'app pour ouvrir l'OAuth à des comptes clients hors de notre organisation. Si les scopes Search Console et GA sont classés sensibles (non vérifié), il faut aussi une justification, une vidéo et jusqu'à 10 jours d'examen. Un administrateur Google Workspace du client peut bloquer une app non approuvée. Selon le volume, un audit de sécurité annuel par un tiers peut s'imposer [6], [7].
2. **Usage limité des données Google.** Aucun transfert à des tiers : envoyer des données Search Console ou GA à un fournisseur de LLM tiers doit se limiter à une fonction visible par l'utilisateur et choisie par lui. Il faut aussi limiter la lecture humaine et le cache [5], [6]. À faire relire par un juriste.
3. **HubSpot et l'IA.** Les Developer Terms du 2026-05-04 interdisent d'entraîner ou d'améliorer des modèles avec les données obtenues par l'API. Inférer à partir des données d'un seul client semble couvert par l'exception, mais son texte exact n'a pas été lu [17]. Ne jamais réutiliser des données CRM d'un client pour un autre client.
4. **Meta : conditions non lues.** L'éligibilité d'un usage commercial par une agence via notre outil n'est pas établie. Une confirmation d'identité est probablement exigée sur un compte personnel, ce qui rend le compte d'une personne indispensable à l'intégration.
5. **Mandat agence → client.** Dans tous les cas, c'est l'utilisateur du compte client qui consent, avec ses propres droits. L'agence n'obtient jamais plus que ce que le client lui a donné. C'est le modèle des quatre éditeurs [2], [13], [18].
6. **Serveurs MCP communautaires.** Pour Search Console et l'Ad Library, les serveurs disponibles ne viennent pas des éditeurs : risque pour la chaîne d'approvisionnement logicielle et pour la garde des jetons. À exclure.

## 7. Recommandation pour F-DIST-5 et F-CPT-6

- **F-DIST-5 : appeler les API officielles en direct, pas de MCP en production.** Les MCP officiels de HubSpot et Pipedrive sont faits pour un assistant piloté par un utilisateur connecté, pas pour une veille nocturne sans personne présente. Celui de GA4 est local, basé sur les identifiants ADC, et son mode multi-tenant est récent. Le serveur `google-analytics-mcp` peut servir de modèle pour l'appel aux deux API GA.
- **Scopes en lecture seule uniquement :** `webmasters.readonly`, `analytics.readonly`, `crm.objects.*.read` (HubSpot), `*:read` (Pipedrive). Pas d'écriture en J2.
- **Autorisation :** un flux OAuth (*authorization code*) par compte client, déclenché par un utilisateur du client. Pour Google, offrir aussi l'option « le client ajoute notre compte de service comme lecteur de la propriété » : pas d'écran de consentement, et le client révoque en retirant l'utilisateur. Pour Search Console, cette voie est à tester avant de la promettre.
- **Meta Ad Library :** ce n'est pas un connecteur sous mandat. Les données sont publiques et consultées avec notre propre jeton. Le traiter à part (veille concurrentielle) après lecture des conditions de l'Ad Library API.
- **F-CPT-6 :** stocker les jetons de rafraîchissement chiffrés hors base, un par couple compte client × fournisseur. Révocation à deux niveaux : (a) chez nous, suppression du jeton et révocation côté fournisseur ; (b) chez le client, retrait de l'app ou de l'utilisateur dans la console du fournisseur. Les endpoints de révocation de chaque fournisseur n'ont pas été lus ici : à documenter avant l'implémentation. Ne jamais journaliser les jetons (NF-3).
- **Préalable au lancement de J2 :** lancer tôt la vérification de l'app OAuth Google. C'est le délai le plus long qui ne dépend pas de nous.

## 8. Incertitudes

- Classification sensible ou restreinte de `webmasters.readonly` et `analytics.readonly` : non lue.
- Compte de service avec l'API Search Console : non documenté par l'API, à tester.
- Ad Library API : étapes d'accès, conditions d'usage, quotas chiffrés : non lus (403).
- Conditions développeur de Pipedrive et texte intégral des Developer Terms de HubSpot : non lus.
- Salesforce : seulement mentionné, non étudié.
- Choix de Pipedrive comme second CRM : faute de donnée de marché lue, ce choix ne repose sur aucune étude de parts de marché en France.

## Sources (consultées le 2026-12-02)

1. Google Cloud, Supported products (MCP) — https://docs.cloud.google.com/mcp/supported-products?hl=en
2. Search Console API, Authorizing requests — https://developers.google.com/webmaster-tools/v1/how-tos/authorizing
3. Indexing API, Prerequisites — https://developers.google.com/search/apis/indexing-api/v3/prereqs
4. Search Console API, Usage limits — https://developers.google.com/webmaster-tools/limits
5. Google APIs Terms of Service (modifiées le 2021-11-09) — https://developers.google.com/terms
6. Google API Services User Data Policy — https://developers.google.com/terms/api-services-user-data-policy
7. Sensitive scope verification — https://developers.google.com/identity/protocols/oauth2/production-readiness/sensitive-scope-verification
8. Google Analytics MCP server (doc) — https://developers.google.com/analytics/devguides/MCP
9. Dépôt googleanalytics/google-analytics-mcp — https://github.com/googleanalytics/google-analytics-mcp
10. GA Admin API quickstart (compte de service) — https://developers.google.com/analytics/devguides/config/admin/v1/quickstart
11. GA Data API quotas — https://developers.google.com/analytics/devguides/reporting/data/v1/quotas
12. GA Admin API quotas — https://developers.google.com/analytics/devguides/config/admin/v1/quotas
13. HubSpot changelog, remote MCP GA (2026-04-13) — https://developers.hubspot.com/changelog/remote-hubspot-mcp-server-is-now-generally-available
14. HubSpot, Integrate with the remote MCP server — https://developers.hubspot.com/docs/apps/developer-platform/build-apps/integrate-with-the-remote-hubspot-mcp-server
15. HubSpot, Scopes — https://developers.hubspot.com/docs/apps/developer-platform/build-apps/authentication/scopes
16. HubSpot, Usage guidelines — https://developers.hubspot.com/docs/developer-tooling/platform/usage-guidelines
17. HubSpot changelog, updated Developer Terms (2026-05-04) — https://developers.hubspot.com/changelog/our-ecosystem-vision-for-the-agent-era-updated-developer-terms
18. Pipedrive newsroom, native MCP server (2026-06-30) — https://www.pipedrive.com/en/newsroom/pipedrive-launches-native-mcp-server-bringing-crm-workflows-directly-into-ai-assistants
19. Pipedrive, Scopes and permissions — https://pipedrive.readme.io/docs/marketplace-scopes-and-permissions-explanations
20. Pipedrive, Rate limiting — https://pipedrive.readme.io/docs/core-api-concepts-rate-limiting
21. Meta, Ads MCP Server overview — https://developers.facebook.com/documentation/ads-commerce/ads-ai-connectors/ads-mcp-server/ads-mcp-server-overview
22. Meta developers blog, Meta Ads MCP server (2026-07-16) — https://developers.facebook.com/blog/post/2026/07/16/meta-ads-mcp-server/
23. Meta Graph API, ads_archive — https://developers.facebook.com/docs/graph-api/reference/ads_archive/
24. Meta Graph API, ArchivedAd — https://developers.facebook.com/docs/graph-api/reference/archived-ad/
25. Meta newsroom, DSA (2023-08-22) — https://about.fb.com/news/2023/08/new-features-and-additional-transparency-measures-as-the-digital-services-act-comes-into-effect/
26. Meta Transparency Center, Ad Library tools — https://transparency.meta.com/researchtools/ad-library-tools
27. Meta newsroom, fin des pubs politiques dans l'UE (2025-07) — https://about.fb.com/news/2025/07/ending-political-electoral-and-social-issue-advertising-in-the-eu/
28. Meta developers blog (2025-10-06) — https://developers.facebook.com/blog/post/2025/10/06/prohibiting-ads-about-social-issues-elections-or-politics-from-running-in-the-eu-due-to-regulation/
29. Meta Graph API, Rate limiting — https://developers.facebook.com/docs/graph-api/overview/rate-limiting/
30. Salesforce Hosted MCP Servers GA (2026-04-29) — https://developer.salesforce.com/blogs/2026/04/salesforce-hosted-mcp-servers-are-now-generally-available
