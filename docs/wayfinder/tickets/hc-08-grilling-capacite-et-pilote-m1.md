# Capacité : comment mener Holo Compte sans retarder le pilote M1 ?

- Label: `wayfinder:grilling` (HITL)
- Status: closed · Assignee: porteur (grilling du 2026-12-02)
- Blocks: calendrier des jalons J0–J3
- Blocked by: (none — frontier ; hc-06 fermé)

## Question

Avec l'équipe actuelle, que livre-t-on en J0 (2 semaines) sans décaler les prérequis du pilote M1 (D9, lot A2 sécurité de `rgaa-api`, page de revue) ? Quelles exigences P0 du PRD Holo Compte descendent en P1 si la capacité manque ?

## Context

Voir aussi le ticket existant `prd-05-grilling-capacite-et-sequencement.md` : les deux cartes se disputent la même capacité. Appeler `grilling`.

## Answer (to record on resolution)

Resolution comment + context pointer in the map's Decisions-so-far.

## Resolution (closed)

Grilling en deux tours, toutes les recommandations retenues ; détail au §0.1 du PRD (v1.4).

- C-1 : avant le lancement du pilote M1, Holo Compte ne mobilise que le **socle commun** ; D5 reste prioritaire.
- C-2 : socle commun = F-INFRA-1 (instance gérée = instance Confort), modèle de données de F-CTL-3 dans la page de revue de M1 (décision sur test, contrôle ou livrable), lanceur d'évaluation agentique + F-EVAL-2. Hors socle : F-MES-1, F-REF-1.
- C-3 : aucune date pour J0a / J0b ; ils suivent le lancement de M1 et le séquencement de prd-05 (toujours ouvert).
- C-4 : F-INFRA-1 ajoutée en P0 (création / destruction par script < 30 min, restauration testée, isolation).
- C-5 : F-MES-1, F-CAR-3, F-AUD-4 passent à J1 ; l'entrée commerciale (DC-2) démarre par délivrabilité, sécurité passive et robots IA.
- C-6 : aucun recrutement avant la porte de J0b ; si elle est franchie, Holo Compte entre dans le scénario de financement (prd-11).
