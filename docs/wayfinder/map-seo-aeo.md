# Wayfinder Map — SEO technique et lisibilité IA (AEO)

> Label: `wayfinder:map` · Tracker: GitHub (`#626` parent, issues d'exécution liées ci-dessous)
> Source: `docs/strategy/PRD-holo-plateforme.md` §5.2 et §8.3, snapshot applicatif audité `master` @ `430801a93355c2ea9277cd544462526d5504c592`; `master` vérifié le 2026-12-12 à `e59a6c7b` (#838) ne change que `scripts/smoke-mcp-http.sh`. Issues #626/#827/#835–#837; worktrees Orca vérifiés le 2026-12-12.

## Destination

Un domaine `seo` intégrable au cycle d'audit qui expose des preuves techniques reproductibles sur l'accès des robots IA et la découvrabilité des pages. La carte est fermée quand le périmètre, l'ordre d'exécution et les exclusions sont décidés. L'implémentation est décrite dans [`2026-12-11-seo-aeo-domain-design.md`](../superpowers/specs/2026-12-11-seo-aeo-domain-design.md) et suivie dans les issues GitHub.

## Notes

- Domaine: famille Visibilité, exigence F-VISD-4. Le terme AEO désigne ici la lisibilité mesurable d'un site pour les moteurs de réponse, pas sa position dans leurs réponses.
- Snapshot applicatif audité: `master` @ `430801a93355c2ea9277cd544462526d5504c592`; le `master` actuel @ `e59a6c7b` n'ajoute que la correction du script smoke MCP (#838). Les changements de l'API/pipeline propagent `compte_id` pour DC-12 (#785), et le spider retrouve son helper de couverture d'inventaire (#785); ils n'intègrent toujours pas robots IA, sitemap ou observations SEO au cycle. Les règles/collectes `robots.txt` sont livrées (#746), mais ne sont pas appelées par le pipeline de production; le helper sitemap est testé, mais sans appelant de production. Le journal réseau Obscura est livré (#616), mais n'est pas encore intégré aux résultats d'audit; les identifiants qualifiés tranche 1 sont livrés (#615).
- Briques existantes à réutiliser: `rgaa-audit-lisibilite-ia`, `rgaa-collecteur-domaine`, `rgaa-spider`, et le helper de liens du sitemap dans `rgaa-orchestrator/src/sitemap_links.rs`; leur branchement au cycle reste à faire.
- Backlog: #626 reste l'issue parent ouverte. #827 est une tranche de recherche aval et attend les preuves du domaine SEO **et** la disponibilité séparée de l'export GSC haché; ses autres dépendances (#746 et #742) sont fusionnées. Les observations AEO seules ne débloquent pas #827.
- Vérification GitHub du 2026-12-12 : #626, #827 et #835–#837 sont ouvertes; les cases d'acceptation de #835–#837 restent décochées. Le corps de #626 a été aligné le 2026-12-12 sur la comparaison exacte champ par champ sans seuil agrégé. La mise à jour a réussi via `gh` après le refus 403 de l'intégration GitHub. Les issues #836 et #837 ont également reçu les contrats détaillés de leur spec locale.
- État revérifié dans Orca le 2026-12-12: le worktree `SERP` est toujours sur `jamon8888/SERP` à `df50ba0a9fceef3efd8c91466f10e394328eef60`, avec des modifications locales non commitées dans Core, API/recherche, stockages, connecteurs, opportunités, rapport et plugins; trois crates non suivis sont présents (`rgaa-analysis-research`, `rgaa-benchmark`, `rgaa-skill-evaluator`). L'agent OpenCode de revue PRD est encore actif. Aucun de ces changements n'est compté comme livré sur `master` ni comme livraison AEO.
- #626 reste ouverte; #835, #836 et #837 restent ouvertes avec leurs cases d'acceptation décochées; #827 reste aval et attend les preuves du domaine SEO ainsi que l'export GSC. Aucune de ces tranches n'est déclarée livrée. La carte distingue le code de `master` du travail local non fusionné.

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
| 4 | Croiser les résultats SEO aux gaps Search Console | #827 existante | Après les preuves #835 et la disponibilité distincte de l'export GSC haché; #746 et #742 sont livrées |

## Map status: LOCAL SCOPE CLOSED — périmètre, ordre et exclusions sont décidés dans la carte et la spec. GITHUB CONTRACT ALIGNMENT CLOSED — le corps de #626 est synchronisé avec le contrat local depuis le 2026-12-12. DELIVERY OPEN — #626 suit le parent fonctionnel; #835–#837 suivent les tranches d'implémentation et restent ouvertes.

## Out of scope

- Score AEO/GEO, visibilité prédite, positions ou citations dans les réponses d'un assistant.
- Génération ou modification automatique de `llms.txt`.
- Authentification/connexion Search Console et analyse de requêtes GSC (issue #827).
- Validation sémantique complète de Schema.org ou éligibilité aux résultats enrichis.
- Crawl multi-domaines illimité ou contournement de `robots.txt`.
