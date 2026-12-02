# 0005 — Une suite de plugins de domaine sur un seul moteur MCP

- Statut : accepté (2026-12-02)
- Contexte d'origine : [PRD Holo Compte](../strategy/PRD-holo-compte-agences-esn.md) §0.3 (S-1, S-2)

## Contexte

Holo se vend comme une **suite de plugins MCP métiers** : un plugin par domaine (accessibilité, délivrabilité,
sécurité passive, assistants IA…), adoptable un par un, plus un plugin Compte qui les réunit. La lecture la plus
directe serait « un serveur MCP par domaine ». Mais chaque domaine s'appuie sur les mêmes captures (Obscura, collecteur
Domaine), sur le même bundle d'audit haché et sur la même fusion déterministe (`rgaa-orchestrator/src/merge.rs`). Et un
paquet de bureau avec Obscura pèse environ 100 Mo (recherche hc-03).

## Décision

**Un seul moteur MCP** (`rgaa-mcp`, futur `holo-mcp`), dont les outils sont **regroupés par domaine** (`a11y.*`,
`deliv.*`, `secu.*`, `compte.*`…). Un groupe n'est exposé que si son plugin de domaine est installé et que la licence
porte la `Feature` correspondante. Le **plugin de domaine** est un plugin agent : skills, agents, commandes et
activation de son groupe ; il ne contient aucune logique métier (F-PLG-4, ADR 0004).

## Conséquences

- L'utilisateur voit une suite et installe un seul moteur : une capture sert tous les domaines actifs, et les preuves
  de tous les domaines vont dans un même bundle, fusionnées selon les mêmes règles.
- Ajouter un domaine = un groupe d'outils et ses contrôles dans le moteur, plus un plugin agent ; pas de nouveau binaire.
- Un plugin écrit par une agence (J3) passe par les sidecars du moteur (`sidecar.rs`) et un plugin agent, pas par un
  serveur MCP séparé, pour que ses preuves soient hachées et contrôlées comme les autres.

## Alternative écartée

Un serveur MCP par domaine. Écartée : onze binaires et onze navigateurs pour une seule visite de site, des preuves
dispersées entre bundles que la fusion déterministe ne peut plus confronter, et environ 1 Go de paquets à installer.
