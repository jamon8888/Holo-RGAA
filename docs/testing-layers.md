# Les couches de test de rgaa-rs

Ce qui tourne, où, et ce que chaque couche prouve — ou ne prouve pas.

| Couche | Job CI | Besoins | Tourne sur chaque PR |
|---|---|---|---|
| Unitaires + intégration Rust | `Build & Test` | — | oui |
| Harnais DOM des sondes JS | `Probe harness (DOM, sans navigateur)` | Node 20 | oui |
| E2E navigateur | `E2E (navigateur)` | binaire Obscura 0.2.4 | oui |
| E2E du crawler | `E2E (spider, serveur local)` | — (serveur HTTP local) | oui |
| Contrôle des comptes dorés | `rgaa-orchestrator/tests/fixture_classification.rs` | Obscura 0.2.4 + CDN axe-core, cassette, sans clé LLM | oui |
| E2E pipeline complet | `E2E (agent + orchestrator…)` | Obscura **+ clé LLM** | **non** |

Les quatre premières sont inconditionnelles : aucune variable de dépôt, aucun
secret à provisionner.

## Runner auto-hébergé (VPS)

Sur le VPS, lancer le conteneur du runner avec un token d'inscription éphémère
créé dans les paramètres Actions du dépôt :

```bash
docker run -d --name holo-runner-1 --restart unless-stopped --network host \
  -e REPO_URL=https://github.com/jamon8888/Holo-RGAA \
  -e RUNNER_TOKEN="$RUNNER_TOKEN" \
  -e RUNNER_NAME=holo-runner-1 \
  -e LABELS=holo \
  -e RUNNER_WORKDIR=/tmp/holo-runner-1 \
  -v /tmp/holo-runner-1:/tmp/holo-runner-1 \
  -v /var/run/docker.sock:/var/run/docker.sock \
  myoung34/github-runner
```

`--network host` rend les ports publiés par les services, dont Postgres,
accessibles depuis le runner. Le même chemin hôte/conteneur pour
`RUNNER_WORKDIR` permet aux actions Docker de monter le workspace. Chaque
runner doit avoir son propre nom et son propre workdir pour éviter les
collisions. `sudo` est fourni par le conteneur pour les étapes `apt-get`;
aucune configuration sudo n'est nécessaire sur le VPS. Pour activer ce runner,
un administrateur du dépôt définit la variable `CI_RUNNER` à `holo` (Settings →
Secrets and variables → Actions → Variables). Les PR venant de forks restent
sur `ubuntu-latest`. Pour désactiver le runner, supprimer `CI_RUNNER` : les jobs
reviennent alors sur `ubuntu-latest`.

L'E2E pipeline complet reste conditionné à `vars.MYIA_E2E_ENABLED == 'true'` et au secret
`MYIA_API_KEY`, ni l'un ni l'autre défini à ce jour. Ses deux tests
(`full_audit`, `obscura_audit`) traversent le pipeline complet et ont réellement
besoin d'une clé LLM : **ils ne sont donc pas vérifiés**, et ne le seront pas
avant que la variable et le secret existent.

### Rejeu hors ligne des comptes dorés

`rgaa-test-corpus/tests/golden_replay.rs::every_golden_account_replays_offline_and_meets_blocking_invariants` parcourt tous les comptes JSON directement dans `golden-accounts/`, exige leur cassette associée, rejoue chaque prompt hors ligne et confronte le verdict déclaré au statut attendu de la fixture ; l’E2E navigateur mesure séparément les fixtures mécanismes réellement enregistrées, dont les deux cas 8.5 complets. Le compte positif exige exactement cinq JSON afin qu’une suppression ou un déplacement fasse échouer le test. Les cinq comptes sont `atelier-accessible`, `media-sans-video`, `titre-document-conforme`, `titre-document-sans-titre` et `atelier-conforme-axe` (liste à jour : voir [le bilan #575](audits/acceptation-575.md)). Les cassettes sont des données fabriquées hors ligne : leur empreinte suit FNV-1a `Cassette::prompt_fingerprint`, sans appel modèle.

Le compte `negative-golden-accounts/preuve-absente.json` ne fait pas partie du parcours positif : `missing_cited_evidence_fails_the_golden_run` vérifie séparément qu’une citation `rgaa:1.1.1` absente fait échouer le seuil bloquant de 100 %.

### Contrôle des comptes dorés (rejeu sans modèle, classification avec navigateur)

Le contrôle charge le compte doré `atelier-accessible`, rejoue sa réponse via
`CassetteBackend`, puis la fait passer par `HoloClient::extract_json`,
`rgaa_agent::verify::map_verdict` et `rgaa_orchestrator::merge_candidates`.
Il classifie aussi la fixture HTML réelle sous Obscura et axe-core : le test
vérifie que la règle axe détecte l'image sans alternative et que la fusion
déterministe conserve `Fail` face à la réponse enregistrée volontairement
contradictoire (`Pass`). Le test négatif garde le contrôle des preuves absentes
et vérifie qu'une attente `Pass` sur le résultat réellement fusionné est rejetée.

Cette couche nécessite le binaire Obscura 0.2.4 et un accès au CDN d'axe-core,
mais aucune connexion à un fournisseur LLM ni clé de modèle. Lancer ce contrôle
depuis `rgaa-rs` :

```bash
RUN_E2E=1 RGAA_E2E_REQUIRED=1 CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 cargo test -p rgaa-orchestrator --test fixture_classification registry_fixtures_are_classified_under_obscura -- --exact
```

Le contrôle tourne dans le job `E2E (navigateur)` à chaque PR ; la suite
`rgaa-test-corpus` vérifie aussi séparément le rejet d'une preuve absente.

`fixture_classification` (`rgaa-orchestrator`) vivait aussi dans ce job, sans
avoir besoin de clé : il ne lit qu'Obscura et le CDN d'axe-core. Il classe sous
Obscura les fixtures `-pass`/`-fail` de chaque mécanisme **à portée d'une page**
non hérité du registre
(`mechanisms.toml`, spec `criteria-coverage-expansion` §4, #261). Les mécanismes
`site` (12.1, 12.2, 12.4, 12.5) n'y passent pas : ils comparent plusieurs pages
d'un crawl, pas une page isolée. Leur logique de comparaison est couverte par les
tests unitaires de `rgaa-orchestrator/src/site_comparison.rs`, sur des observations
synthétiques ; **leurs fichiers de fixtures (`12.x-site-*-pass|fail.html`) ne sont
classés par aucun test aujourd'hui**. Il tourne
désormais dans `E2E (navigateur)`, sans condition, sur un port CDP éphémère.
C'est un choix assumé — on ne peut pas provisionner une clé API dans un commit —
et non un oubli.

Les trois tests de `rgaa-spider/tests/spider_tool_test.rs` ne s'exécutent que sous
`RUN_E2E=1`. Ils ne tournaient nulle part : le job `e2e` qui devait les lancer est
conditionnel et ne les contient pas dans sa liste de `--test`. Ils ont maintenant leur
propre job, `E2E (spider, serveur local)`, sans condition ni secret, qui pose
`RUN_E2E=1` et `RGAA_E2E_REQUIRED=1` : perdre `RUN_E2E` fait échouer le job au lieu de
le laisser passer à vide. Ils crawlent un petit serveur HTTP lancé par le test lui-même
sur `127.0.0.1` : ils avaient d'abord visé `example.com`, ce qui les faisait échouer sur
n'importe quelle panne réseau du runner alors que le crawler était correct.

## Pourquoi cette page existe

Jusqu'à la correction du harnais, les tests `criterion_*_coverage` de
`rgaa-obscura` **ne tournaient nulle part** tout en ressemblant à une
couverture automatisée. Deux gardes empilées, et chacune suffisait :

1. le job E2E était conditionné à `vars.MYIA_E2E_ENABLED == 'true'`, variable
   jamais définie — le job passait au vert en 3 s sur chaque PR ;
2. aucun job ne posait `RUN_E2E=1`, que chaque test vérifie en tête avant de
   sortir **sans rien affirmer**.

La garde `MYIA_E2E_ENABLED` / `MYIA_API_KEY` n'avait aucune raison de s'appliquer
à eux : aucun test de `rgaa-obscura` n'appelle de LLM. Ils payaient un coût
qu'ils n'avaient pas. Ils vivent désormais dans `E2E (navigateur)`, sans
condition. Le job gardé par le secret subsiste pour les tests qui, eux, en
ont besoin — attendre une clé API n'était pas une raison de n'exécuter *rien*.

Un test vert qui n'a rien vérifié est précisément le défaut que cette suite
corrige dans le produit — un `pass` sur le silence. Il n'avait pas sa place
dans son propre harnais.

## Lancer l'E2E navigateur en local

Il faut le binaire Obscura épinglé (`obscura 0.2.4`) **sur le `PATH`**. Les tests
de couverture construisent leur pont par `ObscuraBridge::new()`, qui ne connaît que
le `PATH` : la variable `RGAA_OBSCURA_BIN` est lue par `ObscuraBridge::from_env()`,
que n'utilise aucun d'entre eux, et ne les redirige donc pas. Un autre `obscura`
déjà présent sur le `PATH` (une 0.1.x, par exemple) sera pris à sa place sans
avertissement : vérifier `obscura --version` d'abord.

```bash
cd rgaa-rs
RUN_E2E=1 RGAA_E2E_REQUIRED=1 cargo nextest run -p rgaa-obscura -p rgaa-audit-traceurs -E 'binary(/^criterion_.+_coverage$/) + binary(=network_capture) + binary(=consentement_e2e)'
```

Sans `RUN_E2E=1`, chaque test sort en tête et l'affiche sur stderr. Les deux
jobs E2E posent aussi `RGAA_E2E_REQUIRED=1`, qui rend cette sortie **fatale** :
si la CI perd `RUN_E2E`, le job échoue au lieu de rapporter un vert vide. La
politique vit dans `rgaa_test_corpus::e2e::enabled`
(`crates/rgaa-test-corpus/src/e2e.rs`), partagée par `rgaa-obscura` et
`rgaa-orchestrator` : un seul endroit à relire pour savoir ce qui tourne.

### Ports CDP

Chaque invocation obtient son propre port, via
`ObscuraBridge::with_ephemeral_port()`. Les ports fixes (9341–9347) utilisés
auparavant rendaient deux exécutions concurrentes mutuellement destructrices :
la sonde de disponibilité de `start_server` acceptait *n'importe quelle*
réponse `/json/version` sur le port, donc la seconde exécution s'attachait au
serveur de la première et perdait sa connexion CDP dès que celle-ci sortait.

Pour un port alloué par `with_ephemeral_port()`, `start_server` ne s'attache jamais
à un port déjà occupé, et n'accepte la disponibilité que tant que l'enfant qu'il a
lancé tourne encore : un enfant qui perd le `bind` sort en quelques millisecondes, donc
la réponse d'un serveur étranger n'est plus prise pour la nôtre. Un port perdu ainsi
(entre l'allocation et le `bind` d'`obscura serve`, que l'allocation ne peut pas
réserver) est abandonné pour un nouveau port éphémère, au plus trois tentatives en tout
(`MAX_PORT_ATTEMPTS`) : la course coûte un nouvel essai, plus l'audit. Il signale aussi
un `obscura serve` mort au démarrage avec son code de sortie, et **arrête l'enfant sur
toute erreur de démarrage**, pour qu'un nouvel essai sur le même pont ne soit pas refusé
par son propre serveur résiduel.

**La production aussi (#383).** Les lots de l'orchestrateur (`rgaa-api`), `rgaa-mcp`,
`rgaa-mcp-http` et la CLI `igt` ont chacun leur port éphémère : plus aucun serveur
partagé sur 9222 que le premier audit sorti arrêtait sous les autres. Les serveurs MCP
utilisent `with_deferred_ephemeral_port()`, qui n'alloue le port qu'au premier outil qui
démarre le navigateur — un échec d'allocation est alors l'erreur de cet outil, pas
l'arrêt du serveur entier. Le revers : un serveur `obscura serve` par lot. Pour ne pas
multiplier les workers par le nombre de lots qui se chevauchent, `OBSCURA_WORKERS` (un
par CPU par défaut, avec un minimum de deux pour permettre à chaque pont de démarrer sur
une machine à un CPU) est un **budget pour tout le processus** : chaque pont reçoit au
plus la moitié du budget (arrondie vers le haut), et attend jusqu'à 30 secondes si
aucun worker n'est disponible. Un pont seul n'a donc que la moitié du budget ; pour
retrouver son ancien quota d'un worker par CPU, configurez deux fois le nombre de CPU
(par exemple `OBSCURA_WORKERS=24` sur une machine à 12 CPU). Un budget explicite de 1 ne
peut pas servir deux ponts en même temps : le second attend au plus 30 secondes puis échoue
si le premier tourne toujours. Chaque
processus dispose de son propre plafond.
Seul `with_port(...)` garde la sémantique partagée d'un port fixe, pour qui la demande
explicitement.

## Harnais DOM des sondes (complément, pas substitut)

`crates/rgaa-rules/tests/js/` exécute les chaînes JS embarquées dans
`plan_snippets.rs` et `gap_fix.rs` contre un `document` factice ou jsdom, sous
Node. Pas de navigateur, pas de binaire Obscura, quelques secondes.

```bash
cd rgaa-rs/crates/rgaa-rules/tests/js
npm ci && ./run-harnesses.sh
```

Ce que ça couvre : le parsing du balisage et la sélection de candidats —
l'essentiel de ce qu'une sonde statique doit garantir, et ce qui se casse en
silence quand on retouche un sélecteur. C'est la couche où une régression de
sonde est la moins chère à attraper.

Ce que ça **ne** couvre pas, et pourquoi ça ne remplace pas l'E2E navigateur :
aucun rendu, aucun layout, aucun calcul de style réel, aucun comportement
d'axe-core. Les défauts du genre #371 (une règle axe qui tombe en `incomplete`
via ce pipeline là où un vrai Chrome rend `violations`) ne sont visibles que
dans un navigateur.

`run-harnesses.sh` lance tout `*.js` du répertoire, avec une liste
d'exclusions explicites et justifiées, et échoue si une exclusion est périmée
ou si rien ne reste à lancer. Un nouveau harnais déposé là est donc pris
automatiquement plutôt qu'oublié.

`plan_snippets_check.js` est exclu : c'est un outil de diagnostic, pas un
garde. Il exige `pass === true` sur chaque fixture `-pass`, alors que les
sondes en revue seule ne rendent délibérément jamais `pass`, et il compte
« NO FIXTURE » comme un problème pour les 24 sondes sans fixture déclarée. Il
rapporte 54 problèmes sur un arbre sain. À réécrire en garde (attendre
`outcome`, pas `pass`) ou à retirer.

## Contrôles des plugins agents (SkillEvaluator, Tier 1)

Le workflow `.github/workflows/skill-checks.yml` lance [NVIDIA SkillEvaluator](https://github.com/NVIDIA/SkillEvaluator)
(Tier 1, **sans clé de modèle**) sur les skills de `rgaa-consultant`, `acces-accessibility` et `rgaa-codex` :
qualité (seuil 70/100), schéma, licence, PII, Unicode, sécurité (SkillSpector, Gitleaks, Bandit) et **Harness Check**
(chaque agent profilé, dont Claude Code et Codex, charge-t-il la skill ?). Sur une PR, seules les skills modifiées
sont analysées ; sur `master`, toutes. Mode `strict` : un contrôle requis qui échoue, ou un scanner qui ne tourne pas
(résultat `INCOMPLETE`), fait échouer le job.

- Ce que cette couche prouve : les plugins sont bien formés, sûrs et chargés par les agents. Elle ne prouve **rien**
  sur la justesse des verdicts du moteur (couvert par les couches ci-dessus et par les comptes dorés).
- Workflow et image sont **épinglés** (SHA et digest, version 1.4.0) : l'outil est « Experimental » ; relire avant
  de monter de version.
- Local : `pip install skillevaluator`, puis `skillevaluator harness-check rgaa-rs/plugins/rgaa-consultant` et
  `skillevaluator tier1 <skill> --no-llm` (scanners à installer pour une couverture complète).
- Tiers 2 (recouvrement) et 3 (apport mesuré, avec clé de modèle et Docker) : hors de ce job, voir ADR 0006.

