# Registre des traitements remis à l’agence

> **BROUILLON — sous réserve du juriste (hc-10).** Registre de travail à compléter, vérifier et valider par l’agence et son conseil ; il ne tire aucune conclusion juridique.

| Traitement | Finalité | Données observées | Personnes concernées | Source | Destinataires / sous-traitants | Conservation | Mesures et contrôles |
|---|---|---|---|---|---|---|---|
| Cartographie d’un actif | Inventorier les actifs suivis | URL, domaine, HTML public, en-têtes, métadonnées | Visiteurs et contacts mentionnés publiquement | Actif et sources publiques | Instance Holo, agence | Suivi + 12 mois | Garde anti-adresses privées, cloisonnement par organisation |
| Audit et preuves | Mesurer les contrôles activés et produire un bundle | DOM, captures, réseau, résultats, citations, écarts | Visiteurs dont la page est observée | Capture autorisée / mandat | Instance Holo, agence, fournisseurs autorisés | Bundles : suivi + 12 mois ; captures/DOM complets : 2 derniers passages | Hash des preuves, contrôle des sorties, purge vérifiée |
| Connecteurs | Lire une source autorisée pour un compte client | Données de Search Console, GA4 ou CRM selon scope | Utilisateurs des services connectés | Mandat et OAuth | API officielle, magasin secret, agence | Selon mandat et politique de purge | Scope lecture seule, révocation, aucun jeton en base en clair/journal/bundle |
| Revue et livrables | Préparer un brouillon soumis à relecture | Décisions, impacts, motifs, preuves et empreintes de livrables | Relecteurs et contacts agence | Saisie authentifiée | Agence après approbation | Selon contrat et politique de compte | Aucune approbation ou envoi par un outil agent |
| Télémétrie d’usage | Mesurer l’utilisation de l’instance gérée | Durées, compteurs, coût IA agrégé, corrections | Aucun contenu de page ni nom de compte | Événements moteur | Holo, agence selon contrat | À définir avec l’agence | Agrégats sans contenu, absents de CLI/Souverain |

## Contrôles de remise

- Le registre est associé à la version du DPA et à la date de remise : [à compléter].
- L’agence vérifie les finalités, les catégories, les durées et les destinataires avant validation.
- Toute modification de traitement, de sous-traitant ou de conservation déclenche une nouvelle revue ; le présent brouillon ne vaut pas validation.

