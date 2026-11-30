# Wayfinder Map — PRD unique RGAA Consultant Suite (à partir du PRD v3.1)

> Label: `wayfinder:map` · Tracker: local-markdown (le dépôt est public : la carte contient des chiffres financiers et n'est pas publiée en issues)
> Source : `docs/strategy/PRD-v3.1-revue-et-recalage.md` (revue du PRD v3 du zip `RGAA-Consultant-Suite-package-v3`) et `docs/strategy/PRD-holo-rgaa-europe.md`.

## Destination

Un **PRD unique, réconcilié et sans décision ouverte** : socle produit du dépôt + partie business du v3, avec Q1 à Q14 tranchées, les ADR listés et le scénario financier recalculé. La carte se ferme quand plus rien n'est à décider ; réécrire le texte et corriger le code relèvent de l'exécution (`to-spec`, `to-tickets`), hors carte.

## Notes

- Domaine : audit RGAA 4.1.2 / EAA, vendu aux agences et ESN e-commerce. Vocabulaire : `GLOSSARY.md`.
- Périmètre : décisions business et produit. Le code est hors carte (lot A2 sécurité de `rgaa-api`, `verified_status`) sauf décision d'architecture qui bloque le PRD.
- Skills à consulter : `grilling` + `domain-modeling` (tickets HITL), `research` (tickets AFK).
- Recherches en sources primaires uniquement ; aucune donnée du projet (chiffres, clients) dans les requêtes externes.
- Le dépôt est public : ne rien publier de financier sans accord explicite.

### Décisions de cadrage (prises au tracé)

- Socle produit = PRD du dépôt (D1 à D4, #408 à #412) ; le PRD du zip n'est plus qu'une source.
- Segment de tête = agences et ESN e-commerce ; **Cabinets et secteur public ne sont pas gelés** ; consultants et e-commerçants directs restent à positionner.
- Pilote M1 = **lint statique seul** ; CI avec IA en M2, et l'offre à 490–1 690 €/mois est conditionnée à la CI optimisée.
- Crédits : **plafond dur (D3)** ; un audit commencé va toujours à son terme.
- Signature des `ReviewEvent` par clé inaccessible à l'agent **et** hook `PreToolUse`.

## Decisions so far

<!-- une ligne par ticket fermé : gist + lien -->

- [Éligibilité CIR, JEI et aides](tickets/prd-03-research-cir-jei.md): taux 30 % confirmé, mais « 70 % » sans base (assiette = personnel R&D au prorata + forfait 40 %) ; expert RGAA hors champ s'il audite des clients ; CIR de l'année N encaissé en N+1 au plus tôt (remboursement immédiat possible pour PME/JEI) ; exonération sociale JEI post-2025 non confirmée.
- [Seuil marchés publics et UGAP](tickets/prd-02-research-seuil-marches-publics.md): 60 000 € HT sans mise en concurrence depuis le 1er avril 2026 (R. 2122-8, décret 2025-1386), fractionnement interdit ; UGAP exige d'être éditeur ; texte Légifrance non lu en direct (403), à revérifier.
- [Contrat Mistral et GLM 5.3](tickets/prd-01-research-contrat-mistral-glm.md): « IA hébergée en Europe » n'est garantie que via l'endpoint `api.eu.mistral.ai` (×1,1) ; GLM 5.3 non confirmé sur cet endpoint ; ZDR sur demande seulement ; conservation et sous-traitants non vérifiés en source directe.
- [État réel de la route /audit de rgaa-api à HEAD](tickets/prd-04-research-audit-route-etat-reel.md): `/audit` et `/audit/:id` sans authentification, écoute `0.0.0.0:3000`, aucun filtre SSRF (y compris pour `/v1/batches`), aucun test ; le lot A2 reste entier et bloquant avant pilote.
- [Scénario de référence et hypothèses du modèle](tickets/prd-07-grilling-scenario-de-reference.md): central v3 conservé avec cabinets et public actifs ; attrition explicite, lancement commercial T3 2027, consultants plafonnés à 100 en 2029, CIR réaliste encaissé N+1. Besoin de financement central : **1,138 M€** (point bas) ; stress agences seules : 1,903 M€.

## Frontier

Ouverts et sans blocage : [capacité et séquencement](tickets/prd-05-grilling-capacite-et-sequencement.md) · [validation des hypothèses maîtresses](tickets/prd-06-grilling-validation-hypotheses-maitresses.md) · [souveraineté et juge Claude](tickets/prd-08-grilling-souverainete-et-juge-claude.md) · [plan B](tickets/prd-09-grilling-plan-b.md)

Bloqués : [offre et prix](tickets/prd-10-grilling-offre-et-prix-finaux.md) (hypothèses) · [financement](tickets/prd-11-grilling-financement.md) (plan B et capacité) · [PRD unique et ADR](tickets/prd-12-grilling-prd-unique-et-adr.md) (tous)

## Not yet specified

- Positionnement des consultants et des e-commerçants directs, maintenant que seuls cabinets et public sont confirmés actifs.
- Packs pays et extension européenne (12 packs en bibliothèque, v1 France seule).
- RGAA 5 : calendrier et migration incluse dans l'abonnement.
- Accord DINUM sur l'API de résultats d'Ara.
- Licence (MIT ou autre) et gouvernance du code (protection de `master`, `CODEOWNERS`).
- Extension Chrome : date, installation manuelle contre Web Store.

## Out of scope

- Corrections de code (lot A2, `verified_status`, calculs de taux) : exécution après la carte.
- Réécriture du texte du PRD et de ses annexes : exécution après la carte.
- Plugin NVDA (P-10) et extension du périmètre des plugins d'analyse P-01 à P-09.
