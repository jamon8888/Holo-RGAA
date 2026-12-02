# Wayfinder Map — PRD Holo Compte (agents de compte pour agences et ESN)

> Label: `wayfinder:map` · Tracker: local-markdown (le dépôt est public ; la carte porte des hypothèses de prix et de marché, comme `map-prd-unique-v3.1.md`)
> Source : `docs/strategy/PRD-holo-compte-agences-esn.md` et ses cinq volets d'analyse ; ADR `docs/adr/0004-le-modele-ne-chiffre-pas-les-opportunites.md`.

## Destination

Un **PRD Holo Compte sans décision ouverte** : DC-1 à DC-12 arrêtées (fait, hc-06), ADR 0004 acceptée (fait),
questions Q1 à Q13 tranchées, cadre juridique (mandat, RGPD) validé, et le jalon J0 prêt à être découpé en tickets
d'exécution. La carte se ferme quand plus rien n'est à décider ; écrire le code relève de l'exécution (`to-tickets`), hors carte.

## Notes

- Domaine : extension de Holo-RGAA aux métiers des agences digitales et des ESN. Vocabulaire : `GLOSSARY.md`, section « Comptes clients des agences » (*Agence*, *Compte client*, *Prospect*, *Mandat*, *Actif*, *Contrôle*, *Catalogue*, *Opportunité*, *Levier*, *Brief de compte*, *Écart*, *Compte doré*).
- Le PRD Holo Compte **étend** le PRD Europe sans le modifier : R1–R7, D1–D9 et F-PLG-4 s'appliquent ; le pilote M1 (D5) reste prioritaire (hc-08 : socle commun seul avant M1). **Dépendance externe** : prd-05 (séquencement du pilote) conditionne le démarrage de J0a.
- Skills à consulter : `grilling` + `domain-modeling` (tickets HITL), `research` (tickets AFK), `prototype` (hc-11).
- Recherches en sources primaires uniquement ; aucune donnée de projet (chiffres, agences, comptes clients) dans les requêtes externes.
- Le dépôt est public : ne rien publier de financier non public sans accord explicite.

### Décisions de cadrage (prises au tracé)

- Tracker local-markdown, comme la carte du PRD unique v3.1.
- La contre-revue adversariale du PRD est faite avant la carte et intégrée en v1.1 ; elle n'est pas un ticket.
- Vocabulaire réglé au tracé : « constat » abandonné au profit de *verdict* / *décision de revue* ; « compte » seul évité au profit de *compte client* (collision avec le compte personnel du relecteur).

## Decisions so far

<!-- une ligne par ticket fermé : gist + lien -->

- [Réseau Obscura en HTTPS tiers](tickets/hc-01-research-obscura-reseau-https-tiers.md) : requêtes tierces remontées (9 hôtes tiers sur 10 de Chrome) mais 44 % seulement des URL de Chrome ; ni `securityDetails`, ni redirections, ni échec DNS / TLS ; octets décompressés. F-MES-1 faisable avec réserves ; certificat via le collecteur Domaine ; traceurs = minimum.
- [Dépendance DNS / TLS](tickets/hc-02-research-dependance-dns-tls.md) : `hickory-resolver` 0.26 (tokio seul, résolveur public explicite) ; certificat par reqwest 0.13 + rustls existants et `x509-cert` 0.3, lu même expiré ; garde `forbidden_domain` → `public_http_url` → `PublicResolver` ; piège `builder_with_provider`.
- [Paquet client desktop](tickets/hc-03-research-paquet-client-desktop.md) : `.mcpb` signé par plateforme pour Claude Desktop (seul moyen d'y apporter un MCP local) ; marketplace + `install.sh` pour Claude Code et Codex ; `install.sh` sans Windows ni vérification `.sha256`, clé BYOK en clair.
- [EAA, AI Act, CRA](tickets/hc-04-research-seuils-eaa-france.md) : EAA = loi 2023-171 + décret 2023-931, exemption si < 10 personnes et CA ou bilan ≤ 2 M€, contravention de 5e classe (les 50 000 € relèvent de l'art. 47-1 loi 2005-102) ; AI Act art. 50 en vigueur depuis le 2 août 2026, mention IA à la charge du fournisseur ; CRA hors champ pour sites et SaaS. Sous réserve juriste (hc-10).
- [Connecteurs et API tierces](tickets/hc-05-research-connecteurs-et-api-tierces.md) : MCP officiels pour GA4, HubSpot, Pipedrive, Salesforce, pas pour Search Console ni Meta ; appel direct des API en lecture seule, un OAuth par compte client ; vérification de l'app Google et limites d'usage des données ; Ad Library = données publiques, hors mandat.
- [Arbitrage DC-1 à DC-9 et ADR 0004](tickets/hc-06-grilling-arbitrage-decisions-dc.md) : toutes retenues ou précisées ; entrée par la maintenance prouvée (EAA après D9) ; **instance gérée par agence** (Confort, OVHcloud UE) au lieu de l'auto-hébergement ; ajout de DC-10 (lieu des collectes), DC-11 (BYOK par défaut), DC-12 (sous-traitance, conservation) ; ADR 0004 acceptée ; Q10, Q11 tranchées. PRD v1.3.
- [Capacité et pilote M1](tickets/hc-08-grilling-capacite-et-pilote-m1.md) : socle commun seul avant M1 (F-INFRA-1, modèle de données de F-CTL-3 dans la page de revue, lanceur d'évaluation + F-EVAL-2) ; aucune date pour J0a / J0b, suspendus à prd-05 ; F-MES-1, F-CAR-3, F-AUD-4 à J1 ; aucun recrutement avant la porte de J0b. PRD v1.4.
- [Revue des contrôles hors RGAA](tickets/hc-07-grilling-revue-des-controles.md) : une seule page de revue (celle de M1) à trois files ; tout membre authentifié relecteur ; termes *Approbation* et *Impact métier* ; report des décisions à preuve et version inchangées ; même signature pour tout. PRD v1.5.
- Rappel du porteur (hors ticket) : **suite de plugins MCP pour tous les domaines** ; un plugin par domaine utilisable seul + un plugin Compte ; un seul moteur MCP à outils groupés par domaine ([ADR 0005](../adr/0005-un-moteur-des-plugins-de-domaine.md)) ; feuille de route en plugins par jalon ; une `Feature` par plugin, grille en hc-09. PRD v1.6.
- Demande du porteur (hors ticket) : **les plugins sont évalués par NVIDIA SkillEvaluator** ([ADR 0006](../adr/0006-skillevaluator-evalue-les-plugins.md)) : Tier 1 en CI dès le socle commun (F-EVAL-5), Tier 2 sur le catalogue de la suite, Tier 3 sur des tâches tirées des comptes dorés ; les sorties du moteur restent évaluées par les comptes dorés. Mesure sans clé : plugins existants chargés par les 7 agents, qualité 86–93/100. PRD v1.7.
- [Offre, prix et nom](tickets/hc-09-grilling-offre-prix-et-nom.md) : vente en paliers, tous plugins inclus, unité = *compte client suivi* (passage dans le mois) ; montants après F-EVAL-3 ; Confort par défaut, Souveraine sur devis ; palier gratuit local sans plugin Compte ; paliers hors IA ; veille revendue facturée à l'agence ; nom **Annalysa** (antériorité : hc-12). PRD v1.8.

## Frontier

Ouverts et sans blocage : [mandat et RGPD](tickets/hc-10-task-mandat-et-rgpd.md) (juriste ; inclut la confirmation de hc-04 et les points de DC-6 et DC-12) · [antériorité du nom Annalysa](tickets/hc-12-research-anteriorite-nom-annalysa.md) (recherche publique faite : sociétés et paquets sans conflit, `annalysa.com` pris ; **reste les registres de marques**, à faire par un humain)

Bloqués : [prototype du brief de compte](tickets/hc-11-prototype-brief-de-compte.md) (hc-10)

## Not yet specified

- Calibration des contrôles Assistés hors RGAA (familles de preuve à définir).
- Abstraction des référentiels en données (identifiants qualifiés, périmètres hors enum) : prévue en J2, sans spécification.
- RGESN : périmètre exact et statut réglementaire, non confirmés par la recherche.
- Place de marché de skills et sidecars écrits par les agences (J3).

## Out of scope

- Écriture du code de J0 : exécution après la carte.
- Modifications du pilote M1 et du PRD Europe.
- Analytics des réseaux sociaux, pilotage de campagnes, base de leads technographique (non-objectifs du PRD).
