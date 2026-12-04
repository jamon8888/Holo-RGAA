# Plugin Compte

Plugin de domaine Compte sur le moteur `rgaa-mcp` partagé. Configurez `RGAA_COMPTE_BASE_URL` et `RGAA_COMPTE_API_KEY` vers l'API de l'agence ; le portefeuille et son état restent dans son instance Postgres.

Installation depuis le marketplace :

```text
/plugin install rgaa-compte --marketplace jamon8888/Holo-RGAA
```

Les outils couvrent la lecture paginée, la création prospect, l'ajout d'actif, l'import CSV/URL et l'assemblage déterministe d'un brief. Pour `compte_brief`, l'appelant fournit le `compte_id`, les actifs, les passages et constats, puis des références d'opportunité (`regle_id`, `actif`, empreintes de preuve). Le nom, le statut et `mandat_present` viennent de l'API de l'instance ; l'offre, son prix et ses validations sont résolus depuis les fichiers de configuration. Aucun champ d'offre, de prix ou de validation transmis par l'appelant n'est accepté.

Les actifs doivent être déjà rattachés au compte (`GET /v1/comptes/{id}/actifs`). Les empreintes d'opportunité proviennent encore de l'appelant et ne sont pas reliées à une source d'audit vérifiée ; cette limite demeure jusqu'à F-ASN-3 (#622).

Dans la configuration du plugin Claude Code, renseignez ensemble les chemins vers le catalogue TOML, le registre TOML des leviers et le fichier TOML des règles d'opportunités. Ces chemins facultatifs sont demandés par `userConfig` et transmis au processus `rgaa-mcp` par son environnement. Si aucun des trois n'est configuré, le brief reste disponible sans opportunités et l'indique clairement ; une configuration partielle est refusée. Les passages et constats restent fournis par l'appelant : le branchement aux bundles d'audit n'est pas encore livré.

Un mandat et une clôture de suivi sont des actions humaines. Le modèle peut lire le statut et la présence du mandat, mais ne peut ni créer ni modifier un mandat, ni clôturer le suivi. Aucune action active ni aucun e-mail n'est envoyé.
