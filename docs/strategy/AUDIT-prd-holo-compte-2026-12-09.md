# Audit PRD Holo Compte — éléments ✅ de la checklist (W14), 2026-12-09

## Périmètre et méthode

Audit **en lecture seule** des lignes marquées ✅ ou « à auditer W14 » de
`.orca/drops/CHECKLIST-prd-holo-compte.md`, plus les vérifications demandées NF-7 et du
critère temps de F-CPT-3. Référentiel : `docs/strategy/PRD-holo-compte-agences-esn.md` §7, §9, §10 ;
vocabulaire `GLOSSARY.md` ; ADR 0004-0006 ; règles R1-R14 et DC-4 ; `CLAUDE.md` / `AGENTS.md`.

Aucun code modifié, aucun `cargo build` / `cargo test` lancé (consigne W14) : les verdicts
sont établis par lecture du code, des tests et de `.github/workflows/ci.yml`. « Test qui prouve »
désigne un test **existant dans le dépôt** ; sa présence dans la CI est précisée quand elle est
vérifiable. Les points juridiques (mandat, CRA, DPA) restent **sous réserve du juriste** (hc-04, hc-10).

Verdicts : **conforme** · **partiel** · **non conforme**.

## Tableau exigence → verdict → fichier:ligne → preuve / manque

| Exigence (checklist) | Verdict | Fichier:ligne | Preuve qui prouve le critère / manque |
|---|---|---|---|
| §0 ADR 0004, 0005, 0006 | ✅ conforme | `docs/adr/0004-le-modele-ne-chiffre-pas-les-opportunites.md:1`, `docs/adr/0005-un-moteur-des-plugins-de-domaine.md:1`, `docs/adr/0006-skillevaluator-evalue-les-plugins.md:1` | Trois ADR acceptées et datées (2026-12-02), cohérentes avec DC-4 (moteur déterministe, prix du catalogue, aucun outil d'agent n'écrit de prix). Documents : aucun test applicable. |
| §5 « capture réseau câblée dans `analyze` » | ❌ **non conforme** | `rgaa-rs/crates/rgaa-obscura/src/lib.rs:451` (`capture_network` autonome), `src/results.rs:80` (`AnalyzePageResult` sans champ réseau), `src/lib.rs:2739` (`capture_analysis_page`) | L'API de capture existe et son E2E test (`tests/network_capture.rs:162-216`, lancé en CI `ci.yml:563-564`) prouve le dédup, les octets « décompressés » et le filtrage d'hôtes ; **ni `analyze`, ni `capture_analysis_page`, ni aucun appelant production n'appelle `capture_network`**. Le mot « câblée » de la checklist est inexact. |
| §7 R8 — pas d'opportunité sans preuve hachée | ✅ conforme | `rgaa-rs/crates/rgaa-opportunites/src/lib.rs:177-181` ; test `lib.rs:341` | Le cas « sans preuve » donne 0 opportunité ; seules les entrées `sha256:…` non vides et d'origine autorisée passent. Test unitaire actif en CI. |
| §7 R9 — prix uniquement du catalogue validé | ✅ conforme | `rgaa-rs/crates/rgaa-opportunites/src/lib.rs:218-220` ; tests `lib.rs:328` (« offre non validée » → 0), `lib.rs:358` (prix = catalogue) ; `rgaa-mcp/src/tools/compte.rs:842-866` | Copie exacte de la fourchette validée ; l'outil MCP refuse tout `prix`/`offre`/`validation` fourni par l'appelant. Tests actifs. |
| §7 R12 — prospect passif, refus serveur | ⚠️ **partiel** | `rgaa-rs/crates/rgaa-api/src/compte.rs:56-79` (`ensure_mandate`, 5 `ActiveAction`) ; test `compte.rs:827-873` | Le test table-driven prouve le refus pour les 5 actions de R12 (portée exacte, signataire/document, date ≤ aujourd'hui, statut `client`). **Mais `ensure_mandate` n'est appelé par aucune route serveur** (aucune occurrence hors définition/test) : le critère PRD « test serveur par action active listée » n'est pas satisfait et aucun refus effectif n'est exercé. |
| §7 R13 — levier non revu inutilisable | ✅ conforme | `rgaa-rs/crates/rgaa-leviers/src/lib.rs:121-129` ; test `lib.rs:203-221` ; `rgaa-mcp/src/tools/compte.rs:890` | `usable_levers` ne garde que les leviers relus à une date ≤ aujourd'hui ; le test prouve qu'un levier non revu ou à revue future est écarté, et le test MCP prouve que le brief n'utilise que des leviers revus de données d'instance validées. |
| §9.1 F-CPT-1 — migration 012, 404 inter-org | ⚠️ **partiel** | `rgaa-rs/crates/rgaa-storage/migrations/012_comptes_clients.sql:1-33` ; `rgaa-api/src/compte.rs:328-336` ; test `rgaa-api/tests/tenancy.rs:251-296` | Migration et index `(org_id, …)` conformes ; `get()` filtre `org_id` et renvoie 404. Le test 404 existe mais est **`#[ignore]`** (`tenancy.rs:252`) et `ci.yml:339` ne lance pas les tests ignorés : critère non vérifié en CI. |
| §9.1 F-CPT-2 — mandat + refus serveur | ⚠️ **partiel** | `rgaa-api/src/compte.rs:112-120,470-526` (`record_mandate`) ; tests `compte.rs:827`, `tenancy.rs:509-525` | Le mandat est enregistré (portée, date, signataire, document) et un test actif prouve qu'une clé de scope `audit` ne peut pas l'enregistrer. Le refus serveur des actions actives reste non branché (voir R12). |
| §9.1 F-CPT-3 — import CSV/URL, **30 comptes < 2 min** | ⚠️ **partiel** | `rgaa-api/src/compte.rs:581-665` (`import`, CSV ou URL, `elapsed_ms`) ; tests unitaires `compte.rs:876,936,953` ; **test temps `rgaa-api/tests/tenancy.rs:457-507`** | Oui, il y a un test du critère temps : `imports_thirty_accounts_in_under_two_minutes` importe 30 URL, vérifie 30 comptes et 30 actifs en base, puis `assert!(started.elapsed().as_secs() < 120)` (`tenancy.rs:506`). **Mais il est `#[ignore]`** (`tenancy.rs:458`) avec `DATABASE_URL` requis ; la CI (`ci.yml:339`) ne lance pas les ignorés. Le critère temps n'est donc pas prouvé en CI. |
| §9.2 F-ONB-2 — 9 gabarits + invariants CI | ✅ conforme | `rgaa-catalogue/src/lib.rs:11-31` (`include_str!` des 9 fichiers), `gabarits/*.toml` ; test `lib.rs:313-344` | Le test actif vérifie les 9 identifiants attendus, `validate() == Ok(())`, zéro prix, zéro validation et zéro offre citable. Exécuté par `cargo nextest run --workspace` en CI. |
| §9.3 F-LEV-1 — registre de leviers versionné + invariant CI | ⚠️ **partiel** | `rgaa-leviers/src/lib.rs:15-31,64-129` ; tests `lib.rs:157-221` | Types, validation (source/date/unicité/revue) et test « non revu inutilisable » présents et actifs. **Manque : aucun registre de leviers versionné avec des données réelles dans le dépôt** (ni `leviers.toml` ni données), et aucun job CI qui valide de telles données — seuls des fixtures synthétiques sont testés. R13 est respecté dans la logique. |
| §9.4 F-CAR-2 — robots.txt + garde privée | ✅ conforme | `rgaa-spider/src/egress.rs:45-112` ; tests `egress.rs:118-142`, `rgaa-api/tests/tenancy.rs:851-865` ; `rgaa-orchestrator/src/sitemap_links.rs:265,391-402` | Tests actifs : IP privées/loopback/link-local/métadonnées refusées, IPv4 embarquées dans IPv6 refusées, réponse DNS mixte refusée, et liens `Disallow` non requis. Critère PRD « URL privée refusée » prouvé. |
| §9.4 F-CAR-3 — détection de stack | ✅ conforme | `rgaa-collecteur-domaine/src/stack.rs:131` ; tests `tests/stack.rs:57-118` (`les_stacks_dorees_sont_reconnues_sans_version_inventee`), `133-153` | 23 composants attendus, 22 reconnus (95,7 % ≥ 90 %, seul `react` non exposé manque), chaque preuve observée dans la capture, aucune version inventée ; ambiguïtés d'URL sans version. Tests actifs. |
| §9.5 F-MES-1 — capture réseau, dédup `requestId` | ⚠️ **partiel** | `rgaa-obscura/src/lib.rs:451-753` (dédup par `HashMap<String, NetworkRequest>` en `532`) ; test `tests/network_capture.rs:162-216` ; CI `ci.yml:563-564` | Fixture locale : 5 requêtes exactes, `requestId` uniques, octets `decoded_bytes` renseignés et `transferred_bytes` absents, E2E exécuté en CI avec `RUN_E2E=1`. **Mais la capture n'est pas intégrée à `analyze`/`capture_analysis_page`** (voir §5) : le critère PRD tel qu'écrit n'est pas entièrement couvert. |
| §9.5 F-MES-2 — collecteur Domaine | ✅ conforme | `rgaa-collecteur-domaine/src/dns.rs:42,88,104` ; `http.rs:150-197` ; tests `http.rs:297-380` (dont `certificat_expire_lu_quand_meme:319`, `redirection_vers_une_ip_privee_refusee:350`), `dns.rs:235-347`, `lib.rs:164-179` | Fixtures DNS/TLS locales, certificat expiré lu, IP privée littérale refusée, résolveur public explicite, échec DNS ≠ absence. Tests actifs. |
| §9.5 F-MES-3 — collecte hachée versée au bundle | ⚠️ **partiel** | `rgaa-collecteur-domaine/src/lib.rs:82-88` (`sha256`), `rgaa-audit-delivrabilite/src/lib.rs:155-157` ; tests `rgaa-audit-delivrabilite/tests/controles.rs:361-384`, `rgaa-audit-securite/tests/controles.rs:283-290` | Hash stable et sensible au contenu (valeur figée au test `lib.rs:209-212`), chaque verdict porte `empreinte_collecte`, une collecte altérée d'un octet est refusée. **Manque : aucun test d'intégration « preuve citée dans un `AuditBundle` → hash vérifiable »** ; les auditeurs de domaine n'ont aucun appelant en production. |
| §9.5 F-MES-5 — collecteur Dépôt | ✅ conforme | `rgaa-collecteur-depot/src/lib.rs:26-93` ; tests `tests/inventaire.rs:78-141` (`depot_rust`, `depot_node`, `depot_mixte_python_php_java`), `143-159` (`sans_mandat_zero_requete`) | 3 dépôts de test inventoriés ; sans mandat, zéro requête sortante et conclusion `NeedsReview` ; avec mandat, seuls les paquets publics partent. Tests actifs. |
| §9.6 F-AUD-13 — dépôt / CRA (à auditer W14) | ⚠️ **partiel** | `rgaa-collecteur-depot/src/lib.rs:33-35,92` (`NOTE_CRA`) ; test `tests/inventaire.rs:143-158` | Inventaire sur 3 dépôts et absence de requête sans mandat prouvés. Le levier CRA est **uniquement une note textuelle** (« assisté, ne vaut que pour un produit installé/distribué dont le compte est fabricant ») : aucun jugement assisté ni porte « fabricant/produit installé » implémentée ou testée. Sous réserve du juriste (hc-04). |
| §9.7 F-OPP-1 — règles en données, invariants CI | ⚠️ **partiel** | `rgaa-opportunites/src/lib.rs:53-118` ; tests `lib.rs:396-417` ; `opportunites.example.toml:1-3` | Fonctions pures, `deny_unknown_fields`, zéro dépendance LLM ; le test rejette un contrôle au mauvais format et une offre inexistante. **Manque : aucun fichier de règles réel chargé** (l'exemple dit « jamais chargé automatiquement »), `validate` ne vérifie que le format `N.M` et l'existence de l'offre — pas l'existence du contrôle dans un référentiel — et aucun job CI ne valide de règles réelles. |
| §9.7 F-OPP-2 — offre × actif × levier × pourquoi × preuves | ✅ conforme | `rgaa-opportunites/src/lib.rs:158-235` ; test `lib.rs:323-394` | L'objet `Opportunite` porte tous les champs ; le test prouve qu'une opportunité n'existe que si offre validée + levier revu + preuve, et accepte une décision de revue comme origine. |
| §9.7 F-OPP-3 — fourchettes du catalogue | ✅ conforme | `rgaa-opportunites/src/lib.rs:218-220` ; tests `lib.rs:328,358` ; `rgaa-mcp/src/tools/compte.rs:842-866` | Voir R9 : aucun prix inventé côté moteur ni côté outil MCP. |
| §9.7 F-OPP-4 — classement par impact du relecteur | ✅ conforme | `rgaa-opportunites/src/lib.rs:234` ; test `lib.rs:360-377` | Tri par `impact_relecteur` décroissant ; `Some(99)` en proposition machine ne remonte pas l'actif (`actif-bas` reste après `actif-haut`). |
| §9.7 F-OPP-6 — offres phares au tableau de bord | ⚠️ **partiel** | `rgaa-opportunites/src/cycle.rs:163-197` ; test `cycle.rs:342` ; `rgaa-api/src/opportunite.rs:242-260` ; test `rgaa-api/tests/tenancy.rs:939-941` | Classement déterministe (fréquence × taux de gain, offres encore citables uniquement) et endpoint `GET /v1/comptes/tableau-de-bord` présents. **Manque : aucune interface de tableau de bord dans le dépôt ; le test d'intégration « cycle de vie → tableau de bord, isolé par org » est `#[ignore]`.** |
| §9.10 F-REM-2 — correctifs config/DNS + re-collecte | ✅ conforme | `rgaa-remediation/src/correctifs.rs:795-835` (`verifier`/`reverifier`, `sha256`) ; test `tests/correctifs.rs:452-486` | Pour chaque contrôle : `PasEnPlace` avant collecte, `EnPlace` après re-collecte, et `sha256` égal à celui de la preuve relue. Test actif. |
| §9.12 F-EVAL-2 — rejeu cassette, zéro appel réel en CI | ✅ conforme | `rgaa-holo/src/cassette.rs:141-153` (erreur dure `CASSETTE_MISS`, pas de repli live) ; tests `cassette.rs:179-203` ; `rgaa-test-corpus/tests/golden_replay.rs:12-83` ; CI `ci.yml:339` (`env -u MYIA_API_KEY`) | Le rejeu actif parcourt les 5 comptes dorés sur cassettes ; un prompt absent est une erreur, jamais un appel réel. |
| §9.13 F-DIST-5 — connecteurs sous mandat | ⚠️ **partiel** | `rgaa-connecteurs/src/oauth.rs:112-146,240-273` ; tests `tests/connecteurs.rs:243-309,343-395,397-432,433-466,484-505` | Consentement PKCE, `state` et scopes vérifiés, scopes en écriture refusés, révocation, aucun jeton dans les journaux, zéro appel sans autorisation : prouvés. **Manque : la « vérification de l'app OAuth Google obtenue » (critère PRD) n'est pas établie dans le dépôt** (condition externe, non testable ici). |
| §9.13 F-INFRA-1 — instance gérée OVH | ⚠️ **partiel** | `deploy/instance-agence.sh:4-5,108-160` ; `deploy/tests/test-instance-agence.sh:50-171` | Script create/destroy/backup/restore/purge/revoke avec nom de projet préfixé par `AGENCY_ID`, sauvegarde gzip validée, purge limitée au préfixe de l'agence, restauration refusée si l'API tourne ; test shell local. **Manques : test non appelé par la CI, aucune mesure « créé/détruit en < 30 min », restauration simulée par un shim Docker, aucun test de lecture cross-agence réelle ; issue #574 ouverte.** |
| §10 NF-1 — aucune page authentifiée vers une API externe | ✅ conforme | `rgaa-core/tests/parcours_f_aud_12.rs:63-105` (code `AUTHENTICATED_PAGE_EXTERNAL_API`), `107-123` (local BYOK accepté) | Test actif : mode `managed` même local, BYOK distant et presets locaux redirigés hors du poste sont refusés ; seuls les modèles locaux en BYOK passent. |
| §10 NF-2 — isolation org sur toutes les nouvelles tables | ⚠️ **partiel** | `rgaa-api/src/compte.rs:328-349` ; `rgaa-api/tests/tenancy.rs:787-849` (actif, stockage mémoire), `251-296` (`#[ignore]`) ; `rgaa-storage/tests/tenancy.rs:125-127` (`#[ignore]`) | L'isolation des bundles est prouvée avec `NOT_FOUND` inter-org en mémoire, et les tables 012 filtrent `org_id` dans le code. **Le test 404 sur les nouvelles tables (`comptes_clients`, `actifs`) et le test d'isolation Postgres sont ignorés donc non exécutés en CI.** |
| §10 NF-7 — livrables accessibles (PDF marque blanche, page de revue) | ❌ **non conforme** | `rgaa-report/src/report.rs:584-624` (test ignoré lancé en CI `ci.yml:345-351`) ; `docs/wayfinder/prototype/page-revue.PROTOTYPE.html:6` (prototype jetable) | Le PDF de marque blanche ne vérifie que 4 marqueurs (`/StructTreeRoot`, `/Lang (fr)`, `/Title`, `/Alt (Logo …)`) : ce n'est **pas un audit RGAA du livrable**. Aucune page de revue dans le code — seulement un prototype jetable et des références dans les skills (F-CTL-3/V-1 confié à W1). Critère PRD « audit RGAA de nos propres livrables » non satisfait. |
| §10 NF-8 — même capture → mêmes verdicts automatiques | ⚠️ **partiel** | `rgaa-test-corpus/tests/golden_replay.rs:12-83` ; `rgaa-holo/src/cassette.rs:141-153` ; `rgaa-core/src/types.rs:437,450` | Rejeu hors-ligne des 5 comptes dorés avec verdicts attendus et sérialisation stable des verdicts : prouve la reproductibilité sur des captures figées. **Aucun test ne rejoue deux fois la même capture et ne compare les verdicts automatiques rendus** ; le `✅/?` de la checklist reste justifié. |

## Points saillants

1. **Critère temps de F-CPT-3** : le test existe bien et est conforme à la lettre du PRD
   (`30 comptes`, `< 120 s`, vérification du nombre de lignes en base), mais il est marqué
   `#[ignore]` dans `rgaa-api/tests/tenancy.rs:458`. `ci.yml:339` lance
   `cargo nextest run --workspace` sans `--run-ignored`, et le seul job qui utilise
   `--run-ignored ignored-only` concerne `rgaa-report` (`ci.yml:351`). Le critère n'est donc
   **jamais vérifié automatiquement** ; il faudrait un job Postgres dédié avec
   `--run-ignored ignored-only -E 'test(imports_thirty_accounts_in_under_two_minutes)'`.

2. **R12 / F-CPT-2** : `ensure_mandate` est une fonction pure correcte et bien testée pour les
   cinq actions actives de l'article R12, mais elle n'est branchée sur **aucune route** de
   `rgaa-api` ni sur aucun outil MCP. La checklist ✅ (« refus serveur ») surestime l'état réel.

3. **NF-7** : deux livrables sont concernés. Le PDF marque blanche a des marqueurs d'accessibilité
   vérifiés en CI, ce qui est un début ; la page de revue à trois files n'existe que comme prototype
   jetable. Aucun des deux ne fait l'objet d'un audit RGAA de nos propres livrables.

4. **Tests ignorés et CI** : cinq tests de `rgaa-api/tests/tenancy.rs` et deux de
   `rgaa-storage/tests/tenancy.rs` sont `#[ignore]` (dont F-CPT-1, F-CPT-3, F-VEI-2, NF-2) ;
   `deploy/tests/test-instance-agence.sh` n'est référencé par aucun workflow. Plusieurs ✅ de la
   checklist reposent sur ces tests : leur verdict devrait être lu « code présent, critère non
   vérifié en CI ».

## Limites de l'audit

- Conformément à la consigne W14 : **aucun build ni test n'a été lancé**, aucun code applicatif
  modifié. Les verdicts reposent sur la lecture du code, des tests et des workflows ; l'exécution
  effective des tests CI n'a pas été observée.
- Les assertions sur la CI (« test actif en CI ») déduisent de `ci.yml:339`
  (`cargo nextest run --workspace`, tests ignorés exclus) et des jobs E2E/PDF explicitement cités.
- Les décisions juridiques (mandat hc-10, fabricant CRA hc-04/hc-13, DPA) restent **sous réserve du juriste** ;
  seul leur reflet dans le code a été audité.
- F-REF-1 (🟡 W13/W14) et `baseline::compare` sur contrôles (🟡 W7) ne sont pas des lignes ✅ et
  sortent du périmètre de cet audit ; ils gardent leur verdict 🟡 de la checklist.
