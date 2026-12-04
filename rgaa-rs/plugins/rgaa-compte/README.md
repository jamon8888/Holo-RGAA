# Plugin Compte

Plugin de domaine Compte sur le moteur `rgaa-mcp` partagé. Configurez `RGAA_COMPTE_BASE_URL` et `RGAA_COMPTE_API_KEY` vers l'API de l'agence ; le portefeuille et son état restent dans son instance Postgres.

Installation depuis le marketplace :

```text
/plugin install rgaa-compte --marketplace jamon8888/Holo-RGAA
```

Les outils de cette première tranche couvrent la lecture paginée, la création prospect, l'ajout d'actif, l'import CSV/URL et l'assemblage déterministe d'un brief à partir de données structurées. Les passages et constats doivent être fournis par l'appelant : le branchement aux bundles d'audit n'est pas encore livré.

Un mandat et une clôture de suivi sont des actions humaines. Le modèle peut lire le statut et la présence du mandat, mais ne peut ni créer ni modifier un mandat, ni clôturer le suivi. Aucune action active ni aucun e-mail n'est envoyé.
