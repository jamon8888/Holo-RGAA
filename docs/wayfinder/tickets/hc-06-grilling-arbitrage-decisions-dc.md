# Arbitrer les décisions proposées DC-1 à DC-9 et l'ADR 0004

- Label: `wayfinder:grilling` (HITL)
- Status: closed · Assignee: porteur (grilling du 2026-12-02)
- Blocks: hc-08, hc-09, hc-11, découpage de J0 en tickets d'exécution
- Blocked by: (none — frontier)

## Question

Le porteur retient-il, modifie-t-il ou rejette-t-il chacune des décisions proposées DC-1 à DC-9 du PRD Holo Compte, et l'ADR 0004 (le modèle ne crée pas d'opportunité et ne chiffre rien) ?

## Context

PRD `docs/strategy/PRD-holo-compte-agences-esn.md` §0, contre-revue adversariale intégrée en v1.1 (§16). Appeler `grilling` et `domain-modeling` ; une décision retenue passe de « proposée » à « arrêtée » dans le PRD, l'ADR 0004 passe à « accepté » ou « rejeté ».

## Answer (to record on resolution)

Resolution comment + context pointer in the map's Decisions-so-far.

## Resolution (closed)

Grilling en trois tours, toutes les recommandations retenues ; détail au §0 du PRD (v1.3).

- DC-1 retenue avec repli sur la veille si la porte de J0b échoue ; DC-3 nuancée (niveau le plus haut que la preuve permet) ; DC-4, DC-5 et **ADR 0004 acceptées**, le modèle pouvant proposer en interne des règles ou offres manquantes.
- DC-2 changée : entrée par la **maintenance prouvée** (contrôles *Automatiques*) ; l'EAA après la levée de D9 (#439, #371, #428, #429 ouverts).
- DC-6 : passif = visiteur anonyme, clic de consentement compris (à confirmer en hc-10). DC-7 : porte = brief présenté ou envoyé à un compte client réel, mesurée à 6 semaines, échec sous 2 agences sur 5. DC-8 : ESN à J2 sur demande effective.
- DC-9 remplacée : **instance gérée par agence** (Confort, OVHcloud UE) ; auto-hébergement en Souveraine ; mode poste sans serveur à J3.
- Ajoutées : DC-10 (pages publiques collectées sur l'instance, collecte sous mandat sur le poste), DC-11 (BYOK par défaut, `managed` à J1), DC-12 (Holo sous-traitant et sous-traitant ultérieur autorisé par le mandat ; durées de conservation).
- Q10 et Q11 tranchées (télémétrie compatible avec NF-3 du PRD Europe). Débloque hc-08 et hc-09.
