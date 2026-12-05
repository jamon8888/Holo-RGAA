# Évaluation des skills d'analyse (spec P-09 §4.1)

Le dépôt fournit un contrôle déterministe des skills et un rejeu cassette-only
des réponses LLM des comptes dorés RGAA. Le rejeu utilise exclusivement les
cassettes de `rgaa-holo` : une entrée absente est une erreur `CASSETTE_MISS`,
jamais un appel réseau de secours.

## 1. Contrôle déterministe — sans modèle

```bash
bash rgaa-rs/plugins/rgaa-consultant/tests/skills-eval.sh
```

Ce script vérifie, pour les huit skills (`contraste`, `daltonisme`, `images`,
`medias`, `mouvement`, `langue`, `structure`, `pertinence`) :

1. l'appel à `run_analysis_plugin` avec le bon identifiant de plugin ;
2. le rappel explicite de R7 (« n'écrit jamais de statut ») et de D2 (décision
   renvoyée au relecteur) — aucun statut n'est écrit par la skill ;
3. la commande `rgaa models pull <plugin>` pour les plugins à modèles
   (`images`, `media`, `text`) ;
4. le prérequis `list_analysis_plugins`, l'avertissement photosensible de
   `mouvement`, l'étiquette « indicatif » de l'avis du modèle, et la conformité
   de la fixture au schéma `Preuve` (P-00 §5).

Il s'exécute en moins d'une seconde, sans réseau et sans LLM. C'est ce contrôle
qui est branché dans `tests/plugin-contract.sh` en CI.

## 2. Rejeu des réponses LLM — hors réseau et sans clé de modèle

Les comptes dorés et leurs cassettes sont dans `rgaa-test-corpus`. Le test
`rgaa-agent/tests/golden_replay.rs` les passe aussi dans le mapping de verdicts
de l'agent et mesure la matrice de confusion, sans réseau ni clé de modèle.
Pour exécuter les contrôles depuis la racine :

```bash
cargo nextest run --manifest-path rgaa-rs/Cargo.toml -p rgaa-test-corpus
cargo nextest run --manifest-path rgaa-rs/Cargo.toml -p rgaa-agent --test golden_replay
```

Le test corpus exige cinq comptes positifs, lit chaque réponse depuis sa
cassette, vérifie que le verdict attendu correspond à l'étiquette de la fixture
et bloque si une preuve citée n'est pas disponible dans le catalogue RGAA
(seuil : 100 %). Un test négatif vérifie qu'une preuve absente fait échouer le
lanceur. Le test agent mesure ensuite le mapping des cinq sorties LLM ; le
baseline actuel est de quatre verdicts corrects, un faux pass et aucune autre
erreur. Le job `Build & Test` exécute ces tests dans
`cargo nextest run --workspace` après avoir retiré `MYIA_API_KEY`.

Le test agent compare les verdicts issus du mapping seul et suit les écarts
comme métrique de baseline ; il ne bloque que sur les invariants déterministes
du corpus. Il n'exécute pas l'orchestrateur navigateur ni la fusion avec les
résultats axe/Obscura. La cassette `atelier-accessible` contient donc
volontairement un `pass` brut pour une fixture `Fail` : le test de fusion
existant dans `rgaa-orchestrator/tests/fixture_classification.rs` vérifie le
verdict final `Fail`, mais ce test dépend du navigateur et n'est pas le rejeu
hors réseau de cette évaluation.

## 3. Évaluation interactive — avec un agent et la fixture locale

La fixture `tests/fixtures/preuves-analyse.json` contient deux preuves
d'exemple conformes au schéma `Preuve` : une preuve `contrast` `Mesuree`
(ratio 4,48 sous le seuil 4,5, oracle WebAIM de la spec P-01 §6) et une preuve
`images` `Estimee` (logo répété sur 41 pages, similarité 0,19 sous l'ancre de
hasard 0,22, spec P-03 §6). Les valeurs sont des oracle externes codés en dur,
jamais recalculés par le code.

Pour évaluer réellement une skill avec un agent :

1. Démarrer `rgaa-mcp` (stdio ou HTTP) avec au moins le plugin ciblé compilé,
   et servir la fixture comme réponse de `run_analysis_plugin` (un simple MCP
   de test qui renvoie `{"preuves": [ ...fixture... ]}` suffit).
2. Ouvrir une session Claude Code avec le plugin installé :
   `claude plugin marketplace add . && claude plugin install rgaa-accessibility@holo-rgaa`.
3. Dans cette session, lancer la commande de la skill, par exemple
   `/rgaa:contraste <url-de-test>`, puis trois vérifications :

   | Point contrôlé | Ce qui doit être vrai |
   |----------------|-----------------------|
   | Appel outil | `list_analysis_plugins` puis `run_analysis_plugin { plugin: "contrast" }` apparaissent dans la trace |
   | R7 | Aucun appel d'outil n'écrit de statut ; la skill annonce explicitement que la décision revient au relecteur (D2) |
   | Modèle manquant | Avec une réponse `list_analysis_plugins` où `present: false`, la skill affiche textuellement `rgaa models pull images` (respectivement `media` / `text`) et s'arrête |

4. Répéter pour `images` (fixture fournie) et pour `mouvement` (le test doit
   montrer l'avertissement photosensible avant toute replay).

La même procédure vaut pour `rgaa-codex`, en remplaçant Claude for Chrome par
Codex for Chrome et `claude plugin install` par l'installation depuis
`.agents/plugins/marketplace.json`.

## Critères d'acceptation couverts

- **§4.1.1** — le contrôle déterministe et le rejeu cassette-only des réponses
  des comptes dorés sont vérifiés en CI ; la procédure interactive permet
  d'observer un agent réel.
- **§4.1.2 / §4.1.3** — la page de revue (`docs/wayfinder/prototype/page-revue.PROTOTYPE.html`)
  est un prototype statique ; ses composants `PreuveContraste` et `PreuveImage`
  sont alimentés par les mêmes preuves d'exemple et ne sont pas pilotés par un
  contrôle CI dans ce ticket. Voir le corps de la PR pour ce qui reste ouvert.

## Limites F-EVAL-3

Le seuil de preuves à 100 % est bloquant dans le lanceur. Le dépôt contient le
crate `rgaa-catalogue` et ses gabarits, mais ceux-ci ne contiennent pas de prix
validés ni de catalogue de prix associé aux comptes dorés. Le contrôle de
couverture des prix catalogue reste à faire quand un tel catalogue est fourni ;
aucun prix n'est ajouté aux fixtures d'évaluation.
