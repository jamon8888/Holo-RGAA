# Wayfinder Map — PRD Holo Compte (agents de compte pour agences et ESN)

> Label: `wayfinder:map` · Tracker: local-markdown (le dépôt est public ; la carte porte des hypothèses de prix et de marché, comme `map-prd-unique-v3.1.md`)
> Source : `docs/strategy/PRD-holo-compte-agences-esn.md` et ses cinq volets d'analyse ; ADR `docs/adr/0004-le-modele-ne-chiffre-pas-les-opportunites.md`.

## Destination

Un **PRD Holo Compte sans décision ouverte** : DC-1 à DC-8 arrêtées ou rejetées, ADR 0004 acceptée ou rejetée,
questions Q1 à Q9 tranchées, cadre juridique (mandat, RGPD) validé, et le jalon J0 prêt à être découpé en tickets
d'exécution. La carte se ferme quand plus rien n'est à décider ; écrire le code relève de l'exécution (`to-tickets`), hors carte.

## Notes

- Domaine : extension de Holo-RGAA aux métiers des agences digitales et des ESN. Vocabulaire : `GLOSSARY.md`, section « Comptes clients des agences » (*Agence*, *Compte client*, *Prospect*, *Mandat*, *Actif*, *Contrôle*, *Catalogue*, *Opportunité*, *Levier*, *Brief de compte*, *Écart*, *Compte doré*).
- Le PRD Holo Compte **étend** le PRD Europe sans le modifier : R1–R7, D1–D9 et F-PLG-4 s'appliquent ; le pilote M1 (D5) reste prioritaire tant que hc-08 n'a pas tranché.
- Skills à consulter : `grilling` + `domain-modeling` (tickets HITL), `research` (tickets AFK), `prototype` (hc-11).
- Recherches en sources primaires uniquement ; aucune donnée de projet (chiffres, agences, comptes clients) dans les requêtes externes.
- Le dépôt est public : ne rien publier de financier non public sans accord explicite.

### Décisions de cadrage (prises au tracé)

- Tracker local-markdown, comme la carte du PRD unique v3.1.
- La contre-revue adversariale du PRD est faite avant la carte et intégrée en v1.1 ; elle n'est pas un ticket.
- Vocabulaire réglé au tracé : « constat » abandonné au profit de *verdict* / *décision de revue* ; « compte » seul évité au profit de *compte client* (collision avec le compte personnel du relecteur).

## Decisions so far

<!-- une ligne par ticket fermé : gist + lien -->

## Frontier

Ouverts et sans blocage : [arbitrage DC-1 à DC-8 et ADR 0004](tickets/hc-06-grilling-arbitrage-decisions-dc.md) · [revue des contrôles hors RGAA](tickets/hc-07-grilling-revue-des-controles.md) · [mandat et RGPD](tickets/hc-10-task-mandat-et-rgpd.md) · [réseau Obscura en HTTPS tiers](tickets/hc-01-research-obscura-reseau-https-tiers.md) · [dépendance DNS / TLS](tickets/hc-02-research-dependance-dns-tls.md) · [paquet client desktop](tickets/hc-03-research-paquet-client-desktop.md) · [seuils EAA France](tickets/hc-04-research-seuils-eaa-france.md) · [connecteurs et API tierces](tickets/hc-05-research-connecteurs-et-api-tierces.md) (non urgent)

Bloqués : [capacité et pilote M1](tickets/hc-08-grilling-capacite-et-pilote-m1.md) (hc-06) · [offre, prix et nom](tickets/hc-09-grilling-offre-prix-et-nom.md) (hc-06) · [prototype du brief de compte](tickets/hc-11-prototype-brief-de-compte.md) (hc-06, hc-10)

## Not yet specified

- Calibration des contrôles Assistés hors RGAA (familles de preuve à définir).
- Abstraction des référentiels en données (identifiants qualifiés, périmètres hors enum) : prévue en J2, sans spécification.
- RGESN : périmètre exact et statut réglementaire, non confirmés par la recherche.
- Place de marché de skills et sidecars écrits par les agences (J3).

## Out of scope

- Écriture du code de J0 : exécution après la carte.
- Modifications du pilote M1 et du PRD Europe.
- Analytics des réseaux sociaux, pilotage de campagnes, base de leads technographique (non-objectifs du PRD).
