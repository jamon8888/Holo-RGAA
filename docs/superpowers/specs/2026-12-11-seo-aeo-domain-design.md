# SEO technique et lisibilité IA (AEO) — spécification du domaine

## Statut

Spécification prête pour exécution; la carte Wayfinder a fermé le périmètre et l'ordre des tranches. Les fonctions décrites ne sont pas encore livrées: #835, #836 et #837 restent ouvertes sous le parent #626.

## Overview

Ajouter au cycle de visibilité un domaine `seo` qui rassemble des preuves techniques utiles aux moteurs de recherche et aux robots IA. Le domaine réutilise les collectes et audits déjà livrés, et rend les écarts observés consultables par page. Il ne prédit pas la visibilité dans les réponses d'assistants.

Base de référence applicative: `master` @ `430801a93355c2ea9277cd544462526d5504c592` (2026-12-11). Le `master` vérifié le 2026-12-12 @ `e59a6c7b` ajoute uniquement la correction du script smoke MCP (#838). Depuis `6f276184`, #785 ajoute `compte_id` aux routes audit/bundle/batch et à la persistance du pipeline; le helper d’inventaire du spider est aussi rétabli. Ces changements ne sélectionnent pas le domaine `seo` et ne produisent pas d’observations SEO; les contraintes ci-dessous restent à jour. La carte de décision est [`docs/wayfinder/map-seo-aeo.md`](../../wayfinder/map-seo-aeo.md); les tâches sont suivies par #626 et ses issues d’exécution.

## Goals

- Exposer des constats SEO/AEO factuels dans le même cycle d'audit que les autres domaines.
- Réutiliser le contrôle des directives robots IA livré dans #746, le collecteur Domaine, les résultats du spider/Obscura et le vérificateur de liens sitemap.
- Produire une preuve datée, rattachée à l'URL, avec source, statut de collecte et limites.
- Distinguer une interdiction, une absence, une erreur de collecte et une observation positive.
- Garder des comportements bornés, déterministes et reproductibles dans des tests à serveur local/fixtures.

## Non-goals

- Score « visibilité IA », classement ou promesse de citation dans un assistant.
- Génération ou modification de robots.txt, `llms.txt`, JSON-LD ou de contenu de page.
- Connexion Search Console, calcul de gaps de requêtes, ou recommandation éditoriale (suivi aval par #827).
- Validation sémantique complète du vocabulaire Schema.org.
- Nouveau crawler ou nouveau parseur robots lorsqu'une brique existante suffit.

## Current code and constraints

- `rgaa-audit-lisibilite-ia` évalue les règles `robots.txt` par robot IA à partir de la collecte Domaine (#746), mais la recherche des appelants ne trouve que ses tests; l'orchestrateur ne le lance pas en production.
- `rgaa-collecteur-domaine` collecte et conserve des preuves robots avec garde-fous réseau. Il ne fournit actuellement pas de plafond de corps à 256 KiB pour `llms.txt`; cette lecture doit imposer sa propre limite.
- `rgaa-orchestrator/src/sitemap_links.rs` contient un helper testé qui vérifie au plus 50 liens de même hôte par requête HEAD et respecte robots; il n'a aucun appelant de production et ne produit donc pas encore d'observation pendant un audit.
- `rgaa-spider` conserve le HTML brut avec un plafond actuel de 256 KiB et un indicateur de troncature. Obscura fournit la page rendue.
- `CrawlConfig` sélectionne actuellement un `AuditType` RGAA, pas des domaines; `AuditResult` n'a pas de collection d'observations de domaine. Les critères RGAA agrégés ne doivent pas servir de conteneur aux observations SEO.
- `rgaa-obscura::capture_network` et ses tests existent depuis #616, mais le journal n'est pas consommé par le pipeline d'audit. Son raccordement relève de F-VISD-1; le domaine performance reste suivi séparément par #611/F-VISD-2.
- Aucun lecteur `llms.txt` ni extraction JSON-LD dédiée n'est présent dans le code indexé.
- Le worktree `SERP` (`jamon8888/SERP`, HEAD `df50ba0a`) est toujours sur sa branche, avec des modifications non commitées sur Core, l'API de recherche, le stockage, les connecteurs, les opportunités, le rapport et un nouveau crate benchmark. Ces changements ne sont pas une dépendance de cette spec et ne comptent pas comme livrés.

## Design

### 1. Entrée et portée

- Le domaine reçoit l'URL du site et le périmètre de pages déjà déterminé par le cycle de capture/audit.
- Toute découverte complémentaire réutilise les règles existantes: URL HTTP publique, résolution/egress sûre, même hôte pour les liens, plafond courant de 50 liens et respect de `robots.txt`.
- Les robots IA contrôlés sont ceux configurés par `rgaa-audit-lisibilite-ia`; ajouter un robot est une modification versionnée des contrôles, pas un choix libre à chaque requête.
- Le domaine ne suit pas les URLs trouvées dans `llms.txt`, JSON-LD ou le contenu d'une page.

### 2. Familles de preuves

#### Accès des robots IA

Réutiliser `CollecteurDomaine::collecter_robots` et `LisibiliteIaAuditor`. Exposer par origine, robot et page l'accès `autorisé`, `bloqué` ou `inconnu`, la règle/groupe qui justifie la décision, l'URL de robots consultée, son statut de collecte et son empreinte. Une erreur réseau, un robots absent ou une réponse tronquée conserve la sémantique définie par le collecteur et ne devient pas automatiquement un succès.

#### Statuts, redirections et liens

Réutiliser `check_links` pour les liens de sitemap. Ajouter au résultat SEO l'URL de départ, l'URL finale si connue, le statut HTTP et la chaîne de redirections observable. Garder la limite de même hôte et le plafond à 50; ne pas transformer les liens hors portée ou interdits par robots en erreurs de conformité. Une collecte partielle est explicitement signalée.

#### Lisibilité du contenu par les robots sans JavaScript

Comparer le HTML brut conservé par Spider avec le DOM rendu par Obscura, sans relancer une visite par URL. Extraire le titre (premier `<title>` du HTML brut, `document.title` du DOM rendu), les titres `<h1>`–`<h6>` dans l'ordre du DOM (chaque entrée contient le niveau et le texte), et le texte du premier `<main>`, ou du premier `<article>` si aucun `<main>` n'existe; ne pas utiliser `<body>` comme repli. Pour le texte principal, concaténer les nœuds texte dans l'ordre du DOM en excluant les sous-arbres `script`, `style`, `noscript` et `template`. Le parseur décode les entités HTML; normaliser ensuite Unicode en NFC, remplacer toute suite de caractères d'espacement par une espace ASCII et supprimer les espaces de début/fin. Comparer les valeurs normalisées par égalité exacte, champ par champ, sans seuil de similarité ni score agrégé. Pour chaque champ, distinguer `identique`, `rendu_seulement`, `brut_seulement`, `different` et `absent_des_deux`. Un champ non vide présent uniquement au rendu est un ajout rendu directement observé; une différence n'est pas un verdict de conformité. Si tous les champs sont `absent_des_deux`, l'observation est `needs_review` (aucun contenu comparable). Une troncature du HTML brut rend l'observation incomplète/`needs_review`, même si des différences ont été relevées. Le compte rendu cite les pages, champs et valeurs comparés.

#### Données structurées

Extraire les blocs `<script type="application/ld+json">` des pages du périmètre et analyser chaque bloc comme JSON. Un bloc est valide si son corps est un JSON syntaxiquement valide, même s'il ne contient aucun `@type`. Parcourir récursivement les objets et tableaux dans l'ordre du document, y compris `@graph`; collecter les valeurs chaîne de chaque propriété `@type` (ou les chaînes de ses tableaux) en conservant leur ordre de première apparition et en supprimant les doublons. Rapporter par page le nombre de blocs valides, les types trouvés et les erreurs de parsing avec l'index du bloc. Ne pas affirmer que le balisage respecte Schema.org ou qu'il est éligible à un résultat enrichi.

#### `llms.txt`

Lire uniquement `<origine>/llms.txt` via le collecteur HTTP public, avec redirections sûres et garde-fous d'egress existants. Lire le corps en flux borné et compter les octets après décodage HTTP (par exemple gzip); accepter au plus 256 KiB (262 144 octets). Lire au plus un octet décodé supplémentaire pour distinguer une réponse exactement à la limite d'une réponse trop grande. Si EOF survient à 262 144 octets ou moins, rapporter la taille exacte et le SHA-256 du corps décodé complet. Si au moins 262 145 octets sont observés, arrêter la lecture, conserver et hacher uniquement le préfixe décodé de 262 144 octets, rapporter `retained_bytes=262144` et `decoded_size_bytes_at_least=262145`, puis marquer la preuve incomplète avec état `needs_review`; ne pas prétendre connaître la taille totale. Un `Content-Length` déclaré peut être conservé comme métadonnée HTTP, mais ne remplace pas le comptage décodé. Conserver également le statut, l'URL finale sûre et la date. Comme `rgaa-collecteur-domaine` ne fournit actuellement pas ce plafond de corps, l'implémentation doit l'appliquer spécifiquement à cette lecture. Ne pas suivre les références du fichier, le modifier, ni lui accorder une autorité supérieure aux constats du site.

### 3. Résultat et verdict

- Ajouter `domains: Vec<AuditDomain>` à `CrawlConfig`, avec les valeurs `a11y` et `seo`; l'absence du champ dans les requêtes sérialisées signifie `a11y` pour préserver les clients existants. `audit_type` reste le filtre du référentiel RGAA, distinct du domaine.
- Ajouter `domain_observations: Vec<DomainObservation>` à `AuditResult`, avec `#[serde(default)]` pour lire les audits persistés avant cette évolution. Les observations SEO restent séparées de `PageResult.criteria` et `site_criteria`.
- Une `DomainObservation` contient le domaine, l'URL sujet, la source, l'état (`observed`, `issue`, `needs_review`, `unknown`), le détail, l'horodatage RFC 3339, la complétude et la preuve ou son empreinte.
- `issue` décrit uniquement une condition explicitement observée, par exemple un lien vérifié en 404 ou l'accès interdit à un robot configuré. Une redirection observée n'est pas automatiquement une erreur.
- `needs_review`/`unknown` s'applique aux données absentes, erreurs de collecte, HTML tronqué, réponses non interprétables, contenu comparable entièrement absent et corps `llms.txt` dépassant 256 KiB, ainsi qu'aux cas hors périmètre. Une différence brute/rendue observée sur une capture complète reste un constat `observed`, sans verdict RGAA ni verdict de conformité SEO.
- Les observations de domaine ne modifient pas `passed`, `failed`, `na`, les taux ni l'état de conformité RGAA. Ne pas produire de note AEO ni de prédiction de classement.

### 4. Intégration

- Exposer `domains` dans les entrées partagées API/MCP/CLI/TUI; `domains: ["seo"]` lance le domaine SEO seul et `domains: ["a11y", "seo"]` lance les deux au cours du même audit. Ne pas ajouter un serveur MCP autonome.
- Un audit multi-domaines réutilise la même capture et les mêmes observations de page lorsque c'est possible.
- Les politiques d'URL, l'egress public et les règles robots sont partagées avec les composants existants; pas de client HTTP dédié qui contourne leurs limites.
- L'intégration du journal réseau Obscura à la preuve d'audit reste une tâche de F-VISD-1/#611 et n'est pas un prérequis pour robots IA, liens, JSON-LD ou `llms.txt`.

## Acceptance criteria

- [ ] Le domaine `seo` est sélectionnable dans le cycle et produit un résultat par page/site utilisant le contrat commun.
- [ ] Les observations SEO ne modifient pas les compteurs ni les taux de conformité RGAA; les requêtes sans `domains` gardent leur comportement RGAA historique.
- [ ] Les robots IA réutilisent les règles existantes; les tests couvrent autorisation, refus, statut indisponible, erreur et plusieurs origines.
- [ ] Les liens sitemap restent même-hôte, plafonnés à 50 et soumis à robots; les tests couvrent 2xx, 3xx, 4xx, timeout et cap.
- [ ] L'état de troncature du HTML brut est conservé; un cas tronqué ne peut pas être déclaré conforme.
- [ ] Fixtures HTML couvrent titre, titres `h1`–`h6` (niveau et ordre) et texte `main`/`article`; l'égalité après normalisation exacte, `rendu_seulement`, `brut_seulement`, des valeurs différentes, tous les champs absents, et une capture tronquée produisent les états définis sans seuil agrégé.
- [ ] Fixtures JSON-LD couvrent objet racine, tableau, `@graph` imbriqué, plusieurs blocs, JSON valide sans `@type` et JSON malformé; types dédupliqués dans l'ordre de première apparition, avec erreurs associées à l'index du bloc.
- [ ] Fixtures `llms.txt` couvrent 200, absent, redirection sûre, erreur réseau, corps décodé de exactement 262 144 octets et corps d'au moins 262 145 octets. Le flux compte les octets après décodage HTTP, rapporte la taille exacte sous le cap, ou une borne basse `decoded_size_bytes_at_least=262145` avec `retained_bytes=262144` et le hash du préfixe au-dessus, puis signale `needs_review` sans suivre les liens.
- [ ] Toute URL externe réutilise les garde-fous d'egress; aucune fixture n'accède au réseau public.
- [ ] La sortie ne contient ni score AEO ni classement d'assistants et explique les constats par des preuves traçables.

## Implementation order

1. Intégrer robots IA, vérificateur sitemap et observations de statut/redirection dans le domaine `seo` ([#835](https://github.com/hacienda-1/Holo-RGAA/issues/835), sous le parent #626).
2. Ajouter le diff HTML brut/rendu et l'extraction JSON-LD ([#836](https://github.com/hacienda-1/Holo-RGAA/issues/836)).
3. Ajouter la lecture bornée et read-only de `llms.txt` ([#837](https://github.com/hacienda-1/Holo-RGAA/issues/837)).
4. Relier le domaine SEO à #827 seulement après disponibilité des preuves requises **et** de l'export GSC haché attendu par #827. Les observations AEO seules ne débloquent pas #827.

## Out of scope

- Le score de visibilité IA exclu par le PRD.
- Les recommandations GSC, l'export GSC haché, et les règles d'opportunité de #827; cet export reste une dépendance distincte de la disponibilité du domaine SEO.

## Alignement distant vérifié

Le corps de #626 a été réaligné le 2026-12-12 sur la comparaison exacte, champ par champ, sans seuil agrégé; la modification a été appliquée via `gh` après le 403 de l'intégration GitHub. Les issues #836 et #837 ont aussi été mises à jour avec les règles détaillées HTML/JSON-LD et le cap de 256 KiB décodés. Les trois issues d'exécution restent ouvertes et leurs critères ne sont pas livrés; les changements locaux ou du worktree SERP ne sont pas comptés comme livrés.
- L'évaluation de conformité réglementaire d'une page par un modèle de langage.
