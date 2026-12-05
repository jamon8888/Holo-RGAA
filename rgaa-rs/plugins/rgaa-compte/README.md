# Plugin Compte

Plugin de domaine Compte sur le moteur `rgaa-mcp` partagé. Il dépend du plugin `rgaa-accessibility` (dossier `rgaa-consultant`), seul à déclarer le serveur MCP. Claude Code installe cette dépendance depuis le même marketplace ; les deux plugins partagent alors un seul processus moteur. Installer Compte seul installe aussi les skills d'audit de `rgaa-accessibility` : c'est le compromis actuel. Un plugin socle dédié au moteur sans skills éviterait ces skills supplémentaires, mais ajouterait un paquet et un cycle de publication pour ce correctif ; on réutilise donc le plugin socle existant. Voir la [documentation officielle sur les dépendances de plugins](https://code.claude.com/docs/en/plugins/dependencies).

Configurez `RGAA_COMPTE_BASE_URL` et `RGAA_COMPTE_API_KEY` vers l'API de l'agence ; le portefeuille et son état restent dans son instance Postgres.

Installation depuis le marketplace :

```text
/plugin install rgaa-compte --marketplace jamon8888/Holo-RGAA
```

L'installation du plugin Compte installe aussi sa dépendance `rgaa-accessibility`, qui fournit les outils `compte_*` via `rgaa-mcp`.

Les outils de cette première tranche couvrent la lecture paginée, la création prospect, l'ajout d'actif, l'import CSV/URL et l'assemblage déterministe d'un brief. Pour `compte_brief`, l'appelant fournit le `compte_id`, les actifs concernés, les passages et constats, ainsi que les opportunités déjà évaluées ; le nom, le statut et `mandat_present` sont lus depuis l'API de l'instance. Les passages et constats doivent être fournis par l'appelant : le branchement aux bundles d'audit n'est pas encore livré.

Un mandat et une clôture de suivi sont des actions humaines. Le modèle peut lire le statut et la présence du mandat, mais ne peut ni créer ni modifier un mandat, ni clôturer le suivi. Aucune action active ni aucun e-mail n'est envoyé.
