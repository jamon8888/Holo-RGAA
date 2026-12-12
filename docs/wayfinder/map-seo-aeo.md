# Wayfinder Map — SEO technique et lisibilité IA (AEO)

> Label: `wayfinder:map` · Tracker: GitHub (`#626` parent, issues d'exécution liées ci-dessous)
> Source: `docs/strategy/PRD-holo-plateforme.md` §5.2 et §8.3, snapshot applicatif audité `master` @ `430801a93355c2ea9277cd544462526d5504c592`; `master` vérifié le 2026-12-12 à `e59a6c7b` (#838) ne change que `scripts/smoke-mcp-http.sh`. Issues #626/#827/#835–#837; worktrees Orca vérifiés le 2026-12-12.

## Destination

Un domaine `seo` intégrable au cycle d'audit qui expose des preuves techniques reproductibles sur l'accès des robots IA et la découvrabilité des pages. La carte est fermée quand le périmètre, l'ordre d'exécution et les exclusions sont décidés. L'implémentation est décrite dans [`2026-12-11-seo-aeo-domain-design.md`](../superpowers/specs/2026-12-11-seo-aeo-domain-design.md) et suivie dans les issues GitHub.

## Notes

- Domaine: famille Visibilité, exigence F-VISD-4. Le terme AEO désigne ici la lisibilité mesurable d'un site pour les moteurs de réponse, pas sa position dans leurs réponses.
- Snapshot `master` vérifié: `e59a6c7b` (#838); il n'inclut pas encore la tranche SEO/AEO. PR #839 branche robots IA, sitemap, HTML brut/rendu, JSON-LD et `llms.txt` au résultat d'audit, mais reste non fusionnée. Le travail local de #827 ajoute l'import JSON Search Console authentifié; l'adaptateur réutilise le rapport du connecteur OAuth.
- Briques utilisées: `rgaa-audit-lisibilite-ia`, `rgaa-collecteur-domaine`, `rgaa-spider` et le helper sitemap de `rgaa-orchestrator/src/sitemap_links.rs`; PR #839 les branche au cycle d'audit. L'import GSC est exposé par `POST /v1/research/search-console/import`, avec les mêmes contrôles d'accès de recherche et une limite de corps.
- Backlog: #626 reste l'issue parent ouverte. #827 consomme les observations SEO **et** l'export GSC haché. L'import et le pseudonymat des requêtes sont implémentés localement; la confirmation d'un gap reste conditionnée aux preuves complètes de page, statut et robot autorisé. Les autres dépendances (#746 et #742) sont fusionnées.
- Vérification GitHub du 2026-12-12 : #626, #827 et #835–#837 sont ouvertes; les cases d'acceptation de #835–#837 restent décochées. Le corps de #626 a été aligné le 2026-12-12 sur la comparaison exacte champ par champ sans seuil agrégé. La mise à jour a réussi via `gh` après le refus 403 de l'intégration GitHub. Les issues #836 et #837 ont également reçu les contrats détaillés de leur spec locale.
- État revérifié dans Orca le 2026-12-12: le worktree `SERP` est toujours sur `jamon8888/SERP` à `df50ba0a9fceef3efd8c91466f10e394328eef60`, avec des modifications locales non commitées dans Core, API/recherche, stockages, connecteurs, opportunités, rapport et plugins; trois crates non suivis sont présents (`rgaa-analysis-research`, `rgaa-benchmark`, `rgaa-skill-evaluator`). L'agent OpenCode de revue PRD est encore actif. Aucun de ces changements n'est compté comme livré sur `master` ni comme livraison AEO.
- #626 reste ouverte; #835–#837 sont dans PR #839, non fusionnée. #827 est en cours localement: import JSON et adaptateur de rapport OAuth ajoutés, mais la tranche n'est pas déclarée livrée tant que la confirmation et le raccordement des preuves SEO/robots ne sont pas achevés. La carte distingue `master`, la PR et le travail local.

### Décisions de cadrage

- **Aucune note de visibilité IA ni aucun classement dans les réponses d'assistants.** Les sorties sont des observations vérifiables par URL avec leurs limites.
- **`llms.txt` est lu seulement.** Holo ne le génère ni ne le modifie.
- **Réutiliser les audits robots IA et la vérification de liens existants.** Ne pas créer un deuxième parseur `robots.txt` ni un second client de liens.
- **Pas de crawl sans bornes.** Réutiliser les garde-fous d'egress du spider/collecteur; les liens audités restent même-hôte, plafonnés, et soumis à `robots.txt`.
- **Une preuve absente ou incomplète ne vaut pas conformité.** Le résultat reste à revue/inconnu, avec la cause.
- **Diff HTML déterministe, sans seuil agrégé.** Extraire du HTML brut et du DOM rendu le titre (`title`), les titres de section (`h1`–`h6`, avec niveau et ordre du DOM) et le texte principal (`main`, sinon `article`; aucun repli sur `body`). Normaliser chaque valeur en décodant les entités HTML, en normalisant Unicode NFC, en remplaçant les suites d'espaces par une espace et en supprimant les espaces de début/fin; comparer par égalité exacte, champ par champ, sans similarité ni score. Classer chaque champ `identique`, `rendu_seulement`, `brut_seulement`, `different` ou `absent_des_deux`. Un champ non vide uniquement dans le rendu est un ajout rendu directement observé; une différence n'est pas un verdict de conformité. Si tous les champs sont absents des deux côtés, émettre `needs_review` (aucun contenu comparable). HTML brut tronqué: résultat incomplet/`needs_review`, même si des différences ont été observées. Les fixtures couvrent ces cas et les valeurs identiques après normalisation.
- **Taille de `llms.txt`.** Lecture bornée à 256 KiB décodés, alignée sur le plafond HTML brut de Spider. À la limite exacte, la réponse est complète; à partir de 262 145 octets, conserver/hash le préfixe de 262 144 octets, marquer `needs_review` et ne prétendre connaître que `decoded_size_bytes_at_least=262145`.
- **Search Console et les recommandations de contenu sont hors de ce domaine.** Le croisement de gaps reste suivi par #827 et requiert aussi l'export GSC haché; la disponibilité des observations SEO ne suffit pas.

## Décisions du PRD et preuves déjà livrées

- [PRD plateforme v2.6](../strategy/PRD-holo-plateforme.md): F-VISD-4 actualisée; #626 suivie comme parent, #827 comme dépendance aval; observations SEO séparées des métriques RGAA. Le PRD précise l'ordre #835 → #836 → #837 et l'état de livraison ouvert.
- [Spec du domaine](../superpowers/specs/2026-12-11-seo-aeo-domain-design.md): contrat, preuves, limites de collecte et séquence d'implémentation.
- [#746](https://github.com/hacienda-1/Holo-RGAA/pull/746): contrôle des directives `robots.txt` par robot IA fusionné.
- [#616](https://github.com/hacienda-1/Holo-RGAA/pull/616): journal réseau Obscura fusionné; branchement à l'audit restant.

## Execution slices

| Ordre | Slice | Issue | Dépendance / sortie |
|---|---|---|---|
| 1 | Intégrer robots IA, vérification sitemap et statuts/redirections dans le domaine `seo` | #626 (parent), [#835](https://github.com/hacienda-1/Holo-RGAA/issues/835) | Réutilise #746 et `sitemap_links`; débloque l'intégration aval de #827 |
| 2 | Comparer HTML brut/rendu et exposer les données structurées utiles | [#836](https://github.com/hacienda-1/Holo-RGAA/issues/836) | Réutilise le HTML borné du spider et les observations Obscura; verdicts déterministes |
| 3 | Lire `llms.txt` avec limites et preuve | [#837](https://github.com/hacienda-1/Holo-RGAA/issues/837) | Collecte lecture seule indépendante; raccord au résultat commun après #835 |
| 4 | Importer les preuves Search Console et croiser les gaps avec l’état SEO/robots | #827 | L'API locale importe le JSON haché et l'adaptateur accepte le rapport OAuth; après #835, confirmer seulement avec des preuves SEO/robots complètes, sinon needs_review |

## Map status: LOCAL SCOPE CLOSED — périmètre, ordre et exclusions sont décidés dans la carte et la spec. GITHUB CONTRACT ALIGNMENT CLOSED — #626 et #827 suivent le contrat produit. DELIVERY IN PROGRESS — PR #839 contient #835–#837, sans fusion; import GSC et adaptateur OAuth sont en cours localement sous #827, dont la confirmation des gaps via preuves SEO/robots reste à achever.

## Out of scope

- Score AEO/GEO, visibilité prédite, positions ou citations dans les réponses d'un assistant.
- Génération ou modification automatique de `llms.txt`.
- Aucune donnée GSC ni aucun constat qui dépend d’une exportation incomplète ou non vérifiée; #827 est dans le périmètre et consomme les preuves OAuth ou JSON hachées.
- Validation sémantique complète de Schema.org ou éligibilité aux résultats enrichis.
- Crawl multi-domaines illimité ou contournement de `robots.txt`.
