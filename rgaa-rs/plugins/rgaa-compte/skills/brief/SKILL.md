---
name: brief
description: Préparer un brief de compte avant un rendez-vous à partir des informations fournies et des outils Compte.
---

# Brief de compte

Avant un rendez-vous, appeler `compte_brief` avec le `compte_id`, les actifs concernés, les observations prouvées du passage courant et le passage précédent disponible. Pour demander l'évaluation déterministe, fournir uniquement les références d'entrée attendues par l'outil : il charge la configuration de l'instance. Ne fournissez aucune donnée calculée ni validation humaine, ni champ `mandat`.

Les actifs doivent déjà appartenir au compte indiqué. Les empreintes de preuve fournies par l'appelant ne sont pas vérifiées contre une source d'audit par le moteur. Cette limite reste valable jusqu'à la livraison de F-ASN-3 (#622) : ne présentez pas ces empreintes comme une preuve d'audit vérifiée.

Pour intégrer un portefeuille, utiliser `compte_import` avec un CSV à en-tête `url` ou une liste d'URL. Les nouveaux comptes sont des prospects.

Le statut et la présence d'un mandat sont des informations en lecture seule pour le modèle. La création d'un mandat, toute approbation et la clôture du suivi restent des décisions humaines. Ne déclencher aucune action active ni aucun envoi d'e-mail.
