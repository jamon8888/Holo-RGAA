# Offre, prix et nom commercial de Holo Compte

- Label: `wayfinder:grilling` (HITL)
- Status: closed · Assignee: porteur (grilling du 2026-12-02)
- Blocks: F-DIST-4 (paliers de licence)
- Blocked by: (none — frontier ; hc-06 fermé)

## Question

Prix par agence ou par compte client suivi ? Palier Agence à 79 ou 149 €/mois (hypothèses) ? Palier gratuit limité à 3 comptes clients ? Comment l'offre s'articule-t-elle avec les offres Souveraine et Confort et avec la grille du pilote Europe ? Quel nom (« Holo Compte » est un nom de travail) ?

## Context

PRD §8, étude de marché `etude-existant-offres-agences-esn.md` §6.3. Le dépôt est public : ne pas y écrire de chiffres financiers non publics sans accord.

## Answer (to record on resolution)

Resolution comment + context pointer in the map's Decisions-so-far.

## Contrainte ajoutée (2026-12-02)

Holo est une **suite de plugins de domaine** sur un seul moteur (PRD §0.3, ADR 0005), avec une `Feature` de licence par plugin (S-5). La grille doit trancher : vente **au plugin**, **en suite complète** ou **en paliers** regroupant des plugins ; place du plugin Compte (inclus, ou palier supérieur) ; articulation avec les offres Souveraine / Confort et l'instance gérée (DC-9). Le nom à trouver est celui de la **suite**, et éventuellement des plugins.

## Resolution (closed)

Deux tours, recommandations retenues ; détail au §0.4 du PRD (v1.8).

- O-1 : paliers, tous plugins inclus ; unité = agence + comptes clients suivis.
- O-2 : structure arrêtée ; montants après F-EVAL-3 (J0a), testés à la porte de J0b, hors dépôt public sans accord.
- O-3 : Confort par défaut ; Souveraine sur devis. O-4 : pas de grille ESN avant J2.
- O-5 : nom **Annalysa** ; recherche d'antériorité en hc-12.
- O-6 : palier gratuit = plugins de domaine en local, sans plugin Compte ni instance gérée.
- O-7 : *Compte client suivi* = au moins un passage dans le mois (glossaire).
- O-8 : paliers hors IA ; `managed` à l'usage après F-EVAL-3. O-9 : veille revendue facturée à l'agence.

