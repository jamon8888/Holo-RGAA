# 0007 — Statut et périmètre du RGESN retenus pour les contrôles d'éco-conception

- Statut : **brouillon, à compléter par une personne qualifiée** (ticket #610). Aucun contrôle RGESN, aucune
  référence légale ni aucun numéro de critère ne doit être écrit tant que ce document n'est pas rempli et accepté.
- Date : à renseigner à l'acceptation
- Contexte d'origine : [socle audits métiers](../strategy/socle-audits-metiers-agences-esn.md),
  tickets #610 (cet ADR), #611 (contrôles), #612 (données RGESN)

## Contexte

La recherche n'a pas confirmé le périmètre exact ni le statut réglementaire du RGESN. Un contrôle qui s'appuierait
sur la loi REEN ou sur le RGESN sans cette confirmation serait fragile, et une formulation juridique fausse dans un
rapport client engage l'agence. Cet ADR fixe ce qui est affirmé, avec ses sources, avant que du code ne le reprenne.

## À renseigner (humain)

Ne rien déduire de mémoire ; chaque ligne cite sa source.

| Question | Réponse | Source (URL, version, date de consultation) |
|---|---|---|
| Source officielle et version du référentiel à utiliser | | |
| Ce qui est obligatoire | | |
| Ce qui est recommandé | | |
| Ce qui est facultatif | | |
| Acheteurs concernés (seuils, catégories à confirmer) | | |
| Périmètre retenu pour la première version | | |
| Ce qui est exclu de la première version | | |

## Décision

À écrire après remplissage du tableau.

## Conséquences

- #611 et #612 restent bloqués tant que le statut de cet ADR est « brouillon ».
- Les formulations juridiques sont relues par une personne qualifiée avant d'apparaître dans un rapport client.
- Les identifiants de critères (`rgesn:…`, type `QualifiedId`) ne sont créés qu'à partir de la source citée ci-dessus.
