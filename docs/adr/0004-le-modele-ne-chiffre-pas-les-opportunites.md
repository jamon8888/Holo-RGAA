# 0004 — Dans Holo Compte, le modèle ne crée pas d'opportunité et ne chiffre rien

- Statut : accepté (grilling hc-06, 2026-12-02)
- Date : 2026-12-02
- Contexte d'origine : [PRD Holo Compte](../strategy/PRD-holo-compte-agences-esn.md) (DC-4, DC-5, R8–R11, F-OPP-1, F-CTL-1)

## Contexte

Holo Compte est une équipe d'agents qui travaille le portefeuille d'une agence : cartographier les actifs d'un compte
client, auditer, proposer des missions, préparer le rendez-vous. Dans un produit construit autour d'agents, le
chemin le plus court serait de laisser le modèle lire les verdicts et rédiger directement les opportunités avec
leur prix. Les outils d'audit par IA du marché font exactement cela.

Deux faits s'y opposent. Un chiffre faux présenté par une agence à son client lui coûte ce client, et c'est
précisément la confiance que l'agence nous achète. Et le dépôt a déjà tranché la même question pour les verdicts :
une mesure déterministe l'emporte sur le modèle (`rgaa-orchestrator/src/merge.rs`), aucun outil exposé à un agent
n'écrit un statut (R7), aucune logique métier ne vit dans un plugin agent (F-PLG-4).

## Décision

La création des opportunités, leur chiffrage et le contrôle des sorties destinées à un compte client sont des
**fonctions déterministes du moteur**, exposées en outils MCP :

- une opportunité naît d'une **règle écrite en données** (verdicts ou décisions de revue → offre du catalogue) ;
- ses fourchettes de prix viennent **uniquement du catalogue validé par l'agence** ;
- avant tout envoi, le moteur vérifie que chaque affirmation référence une preuve, que chaque prix existe dans le
  catalogue et que chaque obligation porte sa date ; il bloque la sortie sinon ;
- aucun outil exposé à un agent n'écrit un prix ni ne marque une opportunité comme validée.

Le modèle orchestre, cartographie, explique, rédige et propose des formulations. Il ne décide ni qu'une
opportunité existe, ni ce qu'elle coûte. Il peut **proposer à l'agence, en interne**, une règle ou une offre
qui manque ; elle ne devient active qu'une fois validée par l'agence et couverte par des tests.

## Conséquences

- Une opportunité que le catalogue ou les règles ne prévoient pas n'apparaît pas, même si le modèle la « voit ».
  Le manque se corrige en ajoutant une règle ou une offre, avec ses tests, pas en élargissant le prompt.
- L'onboarding d'une agence passe par la validation explicite de son catalogue : un catalogue vide ne produit
  aucune opportunité.
- Les mêmes entrées donnent les mêmes opportunités, que l'appel vienne d'un agent, de la CLI ou de l'API.

## Alternative écartée

Laisser le modèle proposer opportunités et fourchettes, puis faire relire par l'agence. Écartée : la relecture
humaine n'attrape pas de façon fiable un chiffre plausible mais faux (même raisonnement que R3 pour les verdicts),
et le coût d'une erreur, la confiance du compte client, est supporté par l'agence et non par nous.
