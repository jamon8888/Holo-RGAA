---
name: veille
description: Rassembler les changements et propositions de veille d'un compte, rechercher une évolution réglementaire et déposer une proposition de levier à relire.
---

# Veille réglementaire

Lire les écarts et les propositions exposés par le moteur.

Pour chaque évolution retenue, consulter la source officielle et conserver son URL et la date de consultation.
Présenter séparément le texte source, le levier concerné et l'impact proposé.

Appeler `compte_proposer_levier` pour déposer une proposition avec `source_url` et `consulte_le` renseignés.
Une proposition reste en attente : ne jamais modifier le registre publié, annoncer une publication ou prendre une
décision de revue. La publication appartient à la commande humaine `rgaa leviers approve` après relecture.
