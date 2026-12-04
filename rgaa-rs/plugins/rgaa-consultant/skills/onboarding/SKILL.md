---
name: onboarding
description: Propose an agency offer catalogue draft from its website, references and supplied documents. Use when preparing or updating catalogue.toml for an agency; never approve offers or invent prices.
---

# onboarding — Brouillon de catalogue d'agence

## Objectif

Produire un brouillon `catalogue.toml` à partir des informations publiques du site de l'agence, de ses références et des documents qu'elle fournit. Le résultat est une proposition interne que l'agence doit relire ; ce skill ne valide aucune offre et ne crée aucun prix.

## Procédure

1. Recueille l'URL du site et les documents fournis. Lis uniquement ces sources et les références qu'elles citent. N'effectue aucun achat, connexion ou action active au nom de l'agence.
2. Repère les prestations réellement décrites, leurs intitulés, descriptions et unités. Reformule brièvement sans ajouter de capacités, engagements, résultats, secteurs ou références absents des sources.
3. Pour chaque offre, note la provenance sous la forme d'une URL ou du nom exact du document. Le schéma de `rgaa-catalogue::Offre` ne contenant aucun champ source, consigne ces références dans `catalogue.provenance.toml` :

   ```toml
   [sources]
   "audit-accessibilite" = "https://agence.example/services/accessibilite"
   "refonte-site" = "Plaquette offres 2026.pdf"
   ```

4. Écris le catalogue au format défini par `rgaa-catalogue::Catalogue` et `Offre` : une ou plusieurs tables `[[offres]]` contenant `id`, `intitule`, `description` et `unite`; `prix` et `validation` sont omis par défaut.
5. Vérifie le résultat avec `rgaa-catalogue::verifier_brouillon`, en lui fournissant le contenu des deux fichiers. Présente son rapport avec les fichiers proposés et les sources consultées.

## Garde-fous obligatoires

- **Aucun prix inventé.** Un prix n'est écrit que s'il figure explicitement dans une source de l'agence. Si aucun prix n'est trouvé, le champ `prix` est ABSENT du TOML, jamais vide, estimé, déduit ou repris d'un tarif de marché. Un prix sourcé reste une proposition non validée et doit être signalé comme telle.
- **Aucune validation inventée.** Le champ `validation` est ABSENT pour chaque offre et chaque prix du brouillon. Seul un relecteur de l'agence peut valider une offre ou un prix (F-ONB-3). L'agent ne renseigne jamais un nom de relecteur ni une date de validation.
- **Chaque offre cite ses sources.** Ajoute pour chaque identifiant une URL ou un nom de document dans `catalogue.provenance.toml`, conformément au format ci-dessus. Ne fabrique jamais une URL ou un titre de document.
- **Ne copie jamais le texte d'un concurrent.** N'utilise pas les sites ou documents de concurrents comme source, même pour compléter une offre. Si une source de l'agence cite un concurrent, n'en reproduis pas le contenu.
- Ne présente jamais le brouillon comme un catalogue validé ni ses offres comme citables. R9 réserve les prix présentés à un compte client au catalogue validé par l'agence.

## Sortie

Fournis `catalogue.toml` et `catalogue.provenance.toml`, puis un bref récapitulatif des offres, des prix laissés absents, des sources et des informations manquantes à faire préciser par l'agence. Tout élément non étayé reste absent ou explicitement marqué comme question, jamais complété par déduction.
