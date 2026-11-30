# Scénario de référence et hypothèses du modèle de projection

- Label: `wayfinder:grilling` (HITL)
- Status: closed · Assignee: claude (session courante)
- Blocks: Plan B · Financement
- Blocked by: (resolved)

## Question

Quel scénario fait foi, sachant que cabinets et public restent actifs, et quelles hypothèses ajoute-t-on au modèle : attrition, délai de vente, CIR encaissé à N+1, effectif de vente 2027, volume de consultants ?

## Context

Le modèle du zip a été rejoué : central 826 k€ de besoin, agences seules 1,77 M€, variantes dans `PRD-v3.1-revue-et-recalage.md` §3.1. Appeler `grilling` et `domain-modeling`.

## Answer (to record on resolution)

Resolution comment + context pointer in the map's Decisions-so-far.

## Resolution (closed)

- Le central v3 reste le scénario de référence ; cabinets et secteur public restent actifs. « Agences seules » est un stress publié à côté.
- Attrition explicite : agences 10 %, cabinets 15 %, consultants 30 %, sur site 0 %. Les ajouts de 2027 sont repoussés après le pilote : 10 agences, 25 consultants, 2 cabinets et 1 contrat sur site ; consultants limités à 100 en 2029.
- CIR : 30 % du personnel R&D salarié (développeurs et direction technique), avec forfait 40 % et part R&D de 80 % ; expert RGAA et étiquetage exclus. L'encaissement est porté en N+1.
- Résultats (2027 / 2028 / 2029, k€) : central CA 75 / 702 / 1 741, ARR 202 / 1 015 / 2 185, EBITDA −569 / −536 / −240, point bas de trésorerie **−1 138**. Prudent : −1 856 ; ambitieux : −704 ; agences seules : −1 903.
- Le modèle exécutable est `research/prd-07-modele-v31.py`; il conserve le zip source intact. La part R&D de 80 % et l'équipe fixe entre scénarios restent des hypothèses à valider avant engagement financier.
