# Contrat Mistral et GLM 5.3 : région, conservation, réutilisation des données

- Label: `wayfinder:research` (AFK)
- Status: closed · Assignee: research agent
- Blocks: Souveraineté et message « IA en Europe » · Financement
- Blocked by: (none — frontier)

## Question

Que garantissent réellement les conditions publiques de l'API Mistral pour Mistral Large 4 et pour GLM 5.3 (modèle Z.ai servi par Mistral) : région d'hébergement, durée de conservation des requêtes, non-réutilisation pour l'entraînement, option zéro conservation, sous-traitants ? Les données de pages clientes sont-elles couvertes de la même façon pour les deux modèles ?

## Context

Q4 du PRD v3 est ouverte alors que B.1 affirme déjà « IA hébergée en Europe ». Sources primaires uniquement (docs et CGU officielles). Ne mettre aucune donnée du projet dans les requêtes. Écrire les faits dans `research/prd-01-contrat-mistral-glm.md`, chaque fait avec sa source.

## Answer (to record on resolution)

Resolution comment + context pointer in the map's Decisions-so-far.

## Resolution (closed)

- Faits sourcés : `research/prd-01-contrat-mistral-glm.md` (consulté 2026-11-24, sources Mistral uniquement).
- Défaut : données hébergées EEE ; endpoint `api.eu.mistral.ai` (UE/AELE, x1,1) seul garantit le traitement régional ; `api.mistral.ai` n'a pas de région garantie. Agents/Batch/Files indisponibles en régional.
- ZDR : sur demande, pay-as-you-go, API sans état, accord discrétionnaire ; hors Labs/Preview.
- Entraînement : CGU §4.2 l'exclut sauf exceptions ; DPA §2.3 mentionne un opt-out : ambigu.
- GLM 5.3 : « hosted by Mistral », sans modification ; aucune page ne le distingue de Large 4, mais aucune ne confirme sa disponibilité UE.
- Introuvable : rétention sans ZDR (30 j non vérifié en direct), liste des sous-traitants, GLM sur endpoint EU.
- Conséquence : « IA hébergée en Europe » défendable pour Large 4 via endpoint EU ; pour GLM 5.3, à vérifier par `models.list` EU avant de l'affirmer.
