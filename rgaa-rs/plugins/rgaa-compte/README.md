# Plugin Compte

Plugin de domaine Compte sur le moteur `rgaa-mcp` partagé. Il dépend du plugin `rgaa-accessibility` (dossier `rgaa-consultant`), seul à déclarer le serveur MCP. Claude Code installe cette dépendance depuis le même marketplace ; les deux plugins partagent alors un seul processus moteur. Installer Compte seul installe aussi les skills d'audit de `rgaa-accessibility` : c'est le compromis actuel. Un plugin socle dédié au moteur sans skills éviterait ces skills supplémentaires, mais ajouterait un paquet et un cycle de publication pour ce correctif ; on réutilise donc le plugin socle existant. Voir la [documentation officielle sur les dépendances de plugins](https://code.claude.com/docs/en/plugins/dependencies).

Configurez `RGAA_COMPTE_BASE_URL` et `RGAA_COMPTE_API_KEY` vers l'API de l'agence ; le portefeuille et son état restent dans son instance Postgres.

Installation depuis le marketplace :

```text
/plugin install rgaa-compte --marketplace jamon8888/Holo-RGAA
```

Les outils couvrent la lecture paginée, la création prospect, l'ajout d'actif, l'import CSV/URL et l'assemblage déterministe d'un brief. Pour `compte_brief`, l'appelant fournit le `compte_id`, les actifs, les passages et constats, puis des références d'opportunité (`regle_id`, `actif`, empreintes de preuve). Le nom, le statut et `mandat_present` viennent de l'API de l'instance ; l'offre, son prix et ses validations sont résolus depuis les fichiers de configuration. Aucun champ d'offre, de prix ou de validation transmis par l'appelant n'est accepté.

Les actifs doivent être déjà rattachés au compte (`GET /v1/comptes/{id}/actifs`). Les empreintes d'opportunité proviennent encore de l'appelant et ne sont pas reliées à une source d'audit vérifiée ; cette limite demeure jusqu'à F-ASN-3 (#622).

L'installation du plugin Compte installe aussi sa dépendance `rgaa-accessibility`, qui fournit les outils `compte_*` via `rgaa-mcp`.

Dans la configuration du plugin `rgaa-accessibility` (dépendance installée avec Compte), renseignez ensemble les chemins vers le catalogue TOML, le registre TOML des leviers et le fichier TOML des règles d'opportunités (`catalogue`, `leviers` et `regles`). Ces chemins facultatifs sont transmis au processus partagé `rgaa-mcp` par son environnement. Si aucun des trois n'est configuré, le brief reste disponible sans opportunités et l'indique clairement ; une configuration partielle est refusée.

Pour `compte_brief`, l'appelant fournit les actifs concernés, les passages et constats, ainsi que les références d'opportunité (`regle_id`, `actif`, empreintes de preuve) ; le nom, le statut et `mandat_present` sont lus depuis l'API de l'instance. Les passages et constats restent fournis par l'appelant : le branchement aux bundles d'audit n'est pas encore livré.

## Suivi des opportunités et tableau de bord agence

L'agence saisit le cycle de vie directement sur l'API de son instance ; aucun outil MCP n'écrit un statut.

- `POST /v1/comptes/{id}/opportunites` : `regle_id`, `offre_id`, `actif`, `levier_id`, `preuves` (empreintes `sha256:` suivies de 64 caractères hexadécimaux). Aucun montant n'est accepté.
- `GET /v1/comptes/{id}/opportunites`.
- `POST /v1/comptes/{id}/opportunites/{opportunite_id}/etat` : `etat` (`presentee`, `devis`, `gagnee`, `perdue`) et `motif_perte`, obligatoire pour `perdue`. Seul chemin : proposée → présentée → devis → gagnée ou perdue.
- `GET /v1/comptes/tableau-de-bord` : O2 (`devis / presentees`) et jusqu'à trois offres phares, classées par fréquence × taux de gain parmi les offres encore validées au catalogue et gagnées au moins une fois. `offres_phares` vaut `null` si l'API n'a pas de variable `RGAA_COMPTE_CATALOGUE` (chemin du catalogue TOML).

Un mandat et une clôture de suivi sont des actions humaines. Le modèle peut lire le statut et la présence du mandat, mais ne peut ni créer ni modifier un mandat, ni clôturer le suivi. Aucune action active ni aucun e-mail n'est envoyé.
