# PRD-01 : contrat Mistral et GLM 5.3 (région, conservation, réutilisation)

Consulté le 2026-11-24. Sources primaires Mistral AI uniquement (docs, aide, CGU/DPA). Aucune donnée projet envoyée.
Les extraits ont été lus via un outil de lecture de pages (résumé par modèle) : à revérifier sur la page avant de citer littéralement dans un contrat.

## Faits sourcés

### Modèles
- Mistral Large 4 : id `mistral-large-4`, GA, v26.10, 5 nov. 2026. Aucune région ni politique de données sur la page. https://docs.mistral.ai/models/mistral-large-4
- Z.ai GLM 5.3 : « third-party open weight text model from Z.ai, hosted by Mistral », « served without Mistral modifications ». Endpoint `zai-glm-5-3`, GA, 15 sept. 2026, licence MIT, 1M contexte. Aucune région, aucune politique de données, aucun ZDR mentionné sur la page. https://docs.mistral.ai/models/zai-glm-5-3
- GLM 5.2 déprécié (9/29/2026), remplacé par GLM 5.3. https://docs.mistral.ai/models/zai-glm-5-2

### Région d'hébergement
- Défaut : « By default, your data is hosted in the European Economic Area (EEA) ». Endpoint US explicite = traitement aux États-Unis. Des données peuvent être « temporarily transferred outside of the European Union » selon la fonctionnalité ; les sous-traitants hors UE sont listés dans le Trust Center ; les clients Enterprise peuvent désactiver ces fonctions. https://help.mistral.ai/en/articles/347629-where-do-you-store-my-data-or-my-organization-s-data
- Inférence régionale : `api.mistral.ai` (global, défaut, pas de région garantie), `api.eu.mistral.ai` (« multiple data centers in EU and EFTA countries », x1.1 du tarif), `api.us.mistral.ai`. « Regional endpoints only serve models hosted in that region » ; « Available models vary by region » (vérifier via `models.list` sur l'URL régionale). Plan de contrôle (clés, facturation, analytics) non régional. Indisponibles en régional : Agents, Batch, Files API ; seul le function calling est supporté comme outil. https://docs.mistral.ai/inference/regional-inference
- La page régionale ne cite ni GLM ni aucun modèle tiers.

### Conservation
- Sans ZDR : durée non indiquée sur les pages fetchées (DPA : « duration of the Agreement » ; suppression sous 30 jours après la fin de l'accès, DPA §10.1). https://legal.mistral.ai/terms/data-processing-addendum
- « 30 jours glissants » d'abuse monitoring : mentionné uniquement via un résumé de recherche de la politique de confidentialité ; NON vérifié en lecture directe (la page privacy a été tronquée). https://legal.mistral.ai/terms/privacy-policy/
- DPA §2.3 : le monitoring d'abus s'applique aux API « except ... when zero data retention has been activated ».

### Zéro conservation (ZDR)
- Disponible en pay-as-you-go, appels API sans état uniquement, sur demande motivée, approbation discrétionnaire de Mistral. Exclus : Agents, Batch, Conversations, Libraries, /v1/files, Vibe Work, Chat, traces Studio. S'applique « across models, except Labs and Public Preview models ». Distinct de l'opt-out entraînement. https://docs.mistral.ai/admin/monitor-comply/zero-data-retention ; https://help.mistral.ai/en/articles/347612-can-i-activate-zero-data-retention-zdr

### Réutilisation pour l'entraînement
- CGU commerciales §4.2 : pas d'entraînement sur Customer Data/Outputs sauf exceptions listées (produits opt-in, Feedback, Order Forms, modèles Labs/Preview, §4.3). https://legal.mistral.ai/terms/commercial-terms-of-service
- DPA §2.3 : Mistral (responsable de traitement) peut entraîner « unless Customer is or has opted-out of training » ; le feedback (pouces) est réutilisé indépendamment de l'opt-out. Tension apparente avec CGU §4.2 : AMBIGU, à clarifier (ordre de priorité des documents, opt-out requis ou non par défaut sur l'API payante). https://legal.mistral.ai/terms/data-processing-addendum

### Sous-traitants
- DPA : liste renvoyée à https://trust.mistral.ai/subprocessors ; droit d'opposition 10 jours (§7.2). La page Trust Center est sans contenu accessible sans demande d'accès : LISTE INTROUVABLE publiquement.
- Transferts : pays à décision d'adéquation, sinon garanties/CCT (DPA §8). Art. 46 RGPD cité par l'aide.

## Les deux modèles sont-ils couverts de la même façon ?
- Aucune page officielle ne distingue GLM 5.3 de Mistral Large 4 pour région, rétention ou entraînement : les CGU/DPA sont génériques « Mistral AI Products ». GLM est « hosted by Mistral », donc relève a priori du même cadre, mais la garantie n'est PAS écrite modèle par modèle. INTROUVABLE : confirmation explicite que GLM 5.3 est servi dans l'UE via `api.eu.mistral.ai`. Seule source tierce (Requesty, non primaire, écartée) l'affirme.

## Non trouvé / à demander à Mistral
1. GLM 5.3 disponible sur `api.eu.mistral.ai` ? (appeler `models.list` sur l'endpoint EU avec une clé réelle).
2. Durée exacte de rétention sans ZDR (30 j ?) en source primaire.
3. Liste des sous-traitants (accès Trust Center).
4. Réconciliation DPA §2.3 / CGU §4.2 sur l'entraînement.
5. Politique de confidentialité et partner-served terms : ne mentionnent ni GLM ni Z.ai.
