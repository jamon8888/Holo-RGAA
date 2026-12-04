---
name: brief
description: Préparer un brief de compte avant un rendez-vous à partir des informations fournies et des outils Compte.
---

# Brief de compte

Avant un rendez-vous, appeler `compte_brief` avec le `compte_id`, les actifs concernés, les observations prouvées du passage courant, le passage précédent disponible et les opportunités déjà évaluées par le moteur. L'outil lit lui-même le nom, le statut et `mandat_present` dans l'API de l'instance ; ne fournissez pas de champ `mandat`. Le brief ne calcule ni prix ni opportunité.

Pour intégrer un portefeuille, utiliser `compte_import` avec un CSV à en-tête `url` ou une liste d'URL. Les nouveaux comptes sont des prospects.

Le statut et la présence d'un mandat sont des informations en lecture seule pour le modèle. La création d'un mandat, toute approbation et la clôture du suivi restent des décisions humaines. Ne déclencher aucune action active ni aucun envoi d'e-mail.
