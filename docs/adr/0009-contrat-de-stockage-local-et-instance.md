# ADR 0009 — Contrat de stockage Local et Instance

- **Statut : proposé — à valider par le propriétaire**
- **Date :** 2026-12-04
- **Contexte :** [issue #622](https://github.com/jamon8888/Holo-RGAA/issues/622), F-ASN-3 / constat B3 ; [issue #244](https://github.com/jamon8888/Holo-RGAA/issues/244), B1
- **Référence produit :** PRD Holo plateforme v1.1, PR #619 (ouvert au moment de cette rédaction), décisions U-3, NF-U2, NF-U3 et question Q-U4.

## Décision proposée

Introduire un contrat unique de stockage des audits, utilisable par MCP stdio, MCP HTTP, CLI et TUI, avec les opérations `save_audit`, `get_audit` et `list_audits`. Le contrat a deux backends interchangeables : **Mode Local**, SQLite sur le poste, et **Mode Instance**, API `/v1` authentifiée devant PostgreSQL. Les types échangés représentent un résultat d’audit complet et un résumé de liste ; le backend reste un détail de configuration du moteur.

Un outil qui lance un audit expose explicitement son état de persistance : `stored: true` avec l’identifiant relisible, ou `stored: false` et `storage_error` expliquant pourquoi l’écriture n’a pas abouti. Une erreur de stockage ne doit ni être masquée par un identifiant présenté comme persistant, ni effacer le résultat d’audit encore disponible dans la réponse courante. Tout identifiant renvoyé par un outil doit être relisible par `get_audit_result`, ou être accompagné d’une raison explicite de non-persistance (NF-U3).

`get_audit` distingue trois situations : résultat trouvé, identifiant absent/inaccessible, erreur du backend. Le mode Instance ne doit pas révéler si un identifiant appartient à une autre organisation : l’API renvoie une réponse équivalente à « absent » pour un audit hors périmètre, conformément au contrat déjà documenté par `Storage::get_audit_for_org`.

## Modes

### Mode Local

SQLite est le backend du palier gratuit et fonctionne sans réseau ni télémétrie activée. Le chemin existant du TUI est `~/.rgaa/audits.db` (`rgaa-rs/crates/rgaa-tui/src/storage.rs`, `storage`). Le PRD v1.1 propose `~/.holo`; le choix du chemin de migration/configuration doit donc être arrêté avant implémentation. Réutiliser le comportement SQLite et ses protections de permissions : le TUI limite le répertoire au propriétaire (`0700`) et le fichier (`0600`) sur Unix (`storage.rs`, `Storage::new`).

NF-U2 demande que SQLite et Postgres partagent le même modèle logique pour le bundle et les findings et que les bundles puissent être importés vers une instance. Cela **n’est pas vrai aujourd’hui** : le TUI stocke un `AuditResult` sérialisé dans la colonne `audits.data`; `rgaa-storage` ne dépend que de SQLx/Postgres et ses migrations décrivent notamment `audits`, `findings`, `checkpoints`, `audit_bundle_versions`, puis `org_id` et l’isolation par organisation (`rgaa-rs/crates/rgaa-storage/migrations/001_initial_schema.sql`, `003_tenancy.sql`). La convergence du modèle doit donc être livrée, pas supposée acquise. Garder les migrations existantes Postgres rétrocompatibles; définir un schéma SQLite versionné et un mapping explicite vers le modèle `AuditBundle`/findings.

### Mode Instance

Le moteur appelle l’API de l’instance, qui persiste dans PostgreSQL; il ne se connecte pas directement à la base. Les routes `/v1` existantes comprennent `POST/GET /v1/audit-bundles`, `GET /v1/audit-bundles/:id` et les findings (`rgaa-rs/crates/rgaa-api/src/lib.rs`, `build_app_with_api_keys`). Le serveur authentifie les routes `/v1` avec une clé Bearer, résout `org_id` et applique la portée de la clé (`routes.rs`, `AuthContext`, `StorageApiKeys`). Aujourd’hui, la portée audit déclarée est `audit:write` (`routes.rs`, `AUDIT_SCOPE`) et est demandée pour l’ensemble des routes protégées de ce sous-routeur, y compris les lectures. `admin:*` et `compte:write` sont aussi définies pour leurs routes respectives.

Proposition : réutiliser les routes et le stockage `rgaa-storage` lorsqu’ils représentent bien le contrat, en maintenant une isolation stricte par organisation. Ajouter une portée de lecture dédiée (`audit:read`) seulement si les clients doivent obtenir des droits lecture seule; jusque-là, le contrat doit documenter qu’une clé audit existante ayant `audit:write` est requise par le serveur actuel. Toute nouvelle portée doit être vérifiée route par route et testée contre l’accès inter-organisations. Les secrets restent hors des fichiers suivis et des journaux; configuration locale via le trousseau déjà présent dans le TUI (`rgaa-rs/crates/rgaa-tui/src/keyring.rs`) ou mécanisme opérateur adapté au serveur. Les valeurs d’exemple dans la documentation d’implémentation seront manifestement factices.

## Existant réutilisable et limites constatées

- `rgaa-rs/crates/rgaa-tui/src/storage.rs` : `Storage`, `AuditSummary`, `StorageError`, méthodes `new`, `save_audit`, `get_audit`, `list_audits`, `delete_audit`, et fonction `storage`. Il stocke l’`AuditResult` complet en JSON, sait le relire et liste des résumés. Son API est synchrone et contient un comportement de repli de date invalide à surveiller si elle est reprise telle quelle.
- `rgaa-rs/crates/rgaa-mcp/src/server.rs` : le trait de service de persistance utilisé par le MCP n’expose actuellement que la lecture. `NoOpStorageService::get_audit` retourne toujours `Ok(None)` (définition autour de la ligne 941 sur la branche vérifiée). L’outil `get_audit_result` convertit ce `None` en réponse JSON `null` (autour de la ligne 1325). Le binaire stdio branche `NoOpStorageService` (`rgaa-rs/crates/rgaa-mcp/src/main.rs`); le serveur HTTP fournit aussi ce service dans `default_tool_server` (`rgaa-rs/crates/rgaa-mcp-http/src/lib.rs`).
- `rgaa-rs/crates/rgaa-storage/src/lib.rs` : trait `Storage` asynchrone et `AuditSummary`, opérations globales et variantes `*_for_org`. Il est couplé à `PgPool`; `PostgresStorage` (`src/postgres.rs`) implémente les opérations d’audit et les bundles. Les migrations sont présentes de `001_initial_schema.sql` à `013_compte_fin_suivi.sql`; il n’existe pas d’implémentation SQLite dans ce crate.
- `rgaa-rs/crates/rgaa-api/src/lib.rs` et `src/routes.rs` : API Axum et routes `/v1` authentifiées; `StorageApiKeys` valide clé, portée et organisation via `rgaa-storage`. Les endpoints de bundles ne sont pas un équivalent automatique d’un audit complet : le mapping entre `AuditResult` historique et `AuditBundle` doit être fixé et testé.
- Le rapport associé à #622 indique que l’historique SQLite a été introduit au TUI avant ce constat, et que `NoOpStorageService` est resté utilisé dans MCP. Le code confirme les implémentations présentes; l’historique de commit n’est pas une preuve de comportement runtime sur toutes les installations.

## Options considérées

| Option | Coût et limite |
|---|---|
| Étendre directement le stockage local du TUI et le brancher au MCP | Plus petite première tranche; réutilise SQLite et les tests existants. Risque de faire dépendre MCP du crate TUI, mélange des responsabilités, et API synchrone à isoler des appels async. Acceptable seulement comme étape transitoire si le stockage est extrait ensuite sans duplication de schéma. |
| Ajouter SQLite à `rgaa-storage` et partager un contrat avec `PostgresStorage` | Coût initial supérieur : abstraire le contrat commun, ajouter backend SQLite et migrations/version de schéma, adapter les consommateurs; pas de nouvelle dépendance SQLite dans le crate aujourd’hui. Donne un emplacement naturel au stockage commun sans dépendance vers le TUI. |
| Appeler l’API `/v1` depuis MCP, tout en conservant le SQLite du TUI séparément | Réutilise le service Instance existant, mais maintient deux implémentations locales et deux modèles d’audit; risque élevé de divergence et ne réalise pas U-3. |
| Retourner explicitement « stockage désactivé » sans enregistrer | Corrige l’ambiguïté du `null`, mais ne rend pas l’identifiant relisible et ne satisfait pas F-ASN-3/NF-U3. À garder uniquement comme comportement d’erreur en mode sans backend configuré. |

## Recommandation

Retenir un contrat indépendant du TUI, implémenté dans le crate de stockage commun (ou un crate partagé dédié si les dépendances rendent `rgaa-storage` impropre au SQLite). Le TUI migre ensuite vers ce contrat au lieu de rester propriétaire du seul backend local. La première livraison reste volontairement plus petite : implémenter et brancher le chemin Local `save_audit` + `get_audit` dans MCP, avec état `stored` explicite, afin que `get_audit_result` ne retourne plus `null` après un audit réussi. Les opérations de liste et le backend Instance suivent dans leurs tranches propres.

Le principe de vérification est un test de contrat qui échoue aujourd’hui parce que l’implémentation MCP retourne `Ok(None)`, puis passe après branchement : lancer un audit, vérifier `stored`, puis relire le même identifiant et comparer le résultat. Cette ADR ne contient pas ce test ni aucun changement de code, conformément à son périmètre de conception.

## Tranches livrables

Chaque ligne correspond à une PR dédiée; aucune ne fusionne de sa propre initiative.

| PR | Contenu | Critères d’acceptation |
|---|---|---|
| 1 — lecture MCP Local, plus petite tranche utile | Adapter l’implémentation SQLite locale existante à l’interface MCP, sauvegarder le résultat produit par `audit_url`, puis relire par son ID. Faire évoluer la réponse d’audit pour exposer `stored` et `storage_error` sans prétendre qu’un audit non sauvegardé est relisible. | Test de contrat auparavant rouge sur `NoOpStorageService`, vert avec SQLite : audit MCP → `stored: true` → `get_audit_result` restitue le résultat; erreur SQLite → `stored: false`, `storage_error` explicite et aucun faux succès. Permissions locales vérifiées. |
| 2 — contrat partagé et historique | Ajouter `list_audits` au contrat, déplacer/réutiliser le backend SQLite hors du TUI, faire consommer ce contrat par TUI et MCP; aligner schéma et sérialisation SQLite sur le modèle cible bundle/findings selon NF-U2. | Aller-retour d’audit et liste paginée cohérents entre CLI/TUI/MCP; tests de schéma SQLite; aucune régression de lecture de `~/.rgaa/audits.db` ou migration documentée; aucun identifiant sans état de persistance explicite. |
| 3 — Mode Instance | Implémenter le backend client `/v1` et le mapping audit/bundle, transmettre la clé sans la journaliser, appliquer les portées et le scope organisationnel; garder l’API/Postgres comme autorité de stockage. | Le même test de contrat réussit en Local et Instance; test d’accès refusé sans clé/portée, test 404 inter-organisations; panne API donne `stored: false` et une erreur exploitable, sans fuite de clé. |
| 4 — migration Local → Instance (si Q-U4 est retenue) | Commande ou parcours explicite d’import des bundles locaux, idempotent et reprenable, avec résultat par identifiant. | Export/import vérifié par hash et relecture distante; doublons et interruption n’entraînent ni perte ni écrasement silencieux; l’utilisateur sait quels éléments n’ont pas migré. |

## Questions ouvertes et risques

- **Q-U4 :** le PRD laisse ouverte la possibilité de pousser les bundles du Mode Local vers une instance dès J0. Cette ADR ne tranche pas la disponibilité ni l’interface de synchronisation; la tranche 4 dépend de la décision du propriétaire. Sans elle, l’import peut être différé, mais les données locales restent exportables selon un format défini.
- **Migration Local → Instance :** les formats et entités existants divergent (`AuditResult` JSON dans SQLite, bundle/findings et tenancy dans Postgres). Définir version de schéma, mapping, collision d’identifiants, reprise, vérification d’intégrité et comportement sur doublon avant toute migration. Ne pas supprimer la source locale après un import partiel.
- **Secrets :** une clé Instance dans config, arguments ou journaux serait exposée. Stockage protégé et masquage des erreurs/logs sont des critères bloquants. Cette ADR et ses exemples ne contiennent aucune valeur secrète réelle.
- **Rétention :** aucune durée de rétention propre à ce contrat n’est arrêtée ici. Le PRD Europe contient des propositions de conservation pour bundles, captures et journaux, à valider juridiquement; elles ne doivent pas être extrapolées au stockage local sans décision produit. La suppression doit couvrir bundle et données enfants conformément aux relations Postgres.
- **Dépendance SQLite :** `rgaa-tui` utilise `rusqlite`, tandis que `rgaa-storage` n’active que SQLx/Postgres. Le choix de réutiliser `rusqlite` via extraction ou d’activer SQLite dans une bibliothèque partagée affecte compilation, runtime async et migration; aucun ajout de dépendance n’est autorisé par cette décision sans revue explicite.
- **Autres constats J-1 aperçus, hors périmètre :** le PRD/rapport mentionne B1 (pool navigateur), B2 (relance/contrôle du pool), B4 (IGT/focus) et B7 (secret LLM sur disque). Ils ne sont ni spécifiés ni corrigés par cette ADR.

## Vérification et limites

Vérifié dans les sources de la branche de rédaction : le `NoOpStorageService` du MCP retourne `Ok(None)`; le TUI possède un stockage SQLite avec sauvegarde, lecture, liste et permissions owner-only; `rgaa-storage` expose un trait Postgres, `PostgresStorage`, des variantes tenant-scoped et des migrations jusqu’à `013`; l’API expose des routes `/v1/audit-bundles` et exige actuellement `audit:write` pour les routes de lecture/écriture de ce groupe.

Le contenu pertinent du PRD a été consulté dans le diff du PR #619, qui est ouvert et n’est pas inclus dans `origin/master`; `docs/CODEMAP.md` est absent du checkout. Le contrat proposé, la répartition des tranches, les conséquences de migration et le besoin d’une portée `audit:read` sont des recommandations à valider, pas des comportements existants. Aucun test n’a été ajouté ou exécuté, car le livrable est une ADR sans code; le test rouge/vert décrit ci-dessus reste à réaliser dans la première PR d’implémentation. Aucune autre affirmation runtime, configuration de production ou politique juridique de rétention n’a été vérifiée.
