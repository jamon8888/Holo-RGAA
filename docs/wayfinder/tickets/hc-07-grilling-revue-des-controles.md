# Où un humain pose-t-il la décision de revue d'un contrôle hors RGAA ?

- Label: `wayfinder:grilling` (HITL)
- Status: closed · Assignee: porteur (grilling du 2026-12-02)
- Blocks: F-AUD-5, F-AUD-11, F-AUD-12, F-OPP-2 (opportunités fondées sur des contrôles Assistés)
- Blocked by: (none — frontier)

## Question

Pour un contrôle Assisté (assistant IA, bannière de consentement, UX), la décision de revue se prend-elle sur la page de revue du pilote Europe (F-VIS-8 : compte personnel, lien e-mail, hash de la preuve) ou dans le client agent ? Qui est le relecteur dans une agence de 3 personnes ?

## Context

R5 et R7 du PRD Europe imposent un compte personnel authentifié et interdisent à un outil d'agent d'écrire un statut. Q2 du PRD Holo Compte.

## Answer (to record on resolution)

Resolution comment + context pointer in the map's Decisions-so-far.

## Resolution (closed)

Grilling en un tour, recommandations retenues ; détail au §0.2 du PRD (v1.5).

- V-1 : une seule page de revue (celle de M1) à trois files : tests RGAA, contrôles, livrables.
- V-2 : tout membre authentifié de l'agence est relecteur ; contrôle croisé en réglage à partir de J1.
- V-3 et V-5 : nouveaux termes du glossaire, *Approbation* (envoi d'un livrable) et *Impact métier* (contrôles).
- V-4 : report d'une décision si l'empreinte de la preuve et la version du contrôle sont inchangées ; jamais pour une approbation.
- V-6 : même signature (clé hors de portée de l'agent + hook) pour les trois cibles.
- Écart avec le code : `ReviewEvent` (`rgaa-core/src/types.rs:59`) est à étendre (cible, compte personnel, empreinte) ; inscrit dans F-CTL-3, socle commun.

