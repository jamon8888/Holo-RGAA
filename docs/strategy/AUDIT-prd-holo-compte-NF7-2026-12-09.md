# Audit NF-7 — livrables accessibles

## Périmètre

NF-7 porte sur les livrables produits par Holo : le PDF de marque blanche et la
page de revue. Le dépôt ne contient pas encore la page produit V-1 ;
`docs/wayfinder/prototype/page-revue.PROTOTYPE.html` est une maquette jetable.

## PDF de marque blanche

Le test ignoré `pdf_marque_blanche_est_accessible_et_refuse_une_palette_sous_contraste`
(`rgaa-report/src/report.rs`) produit le PDF avec Chromium puis vérifie :

- la langue française (`/Lang (fr)`) et le titre PDF (`/Title`) ;
- la présence de l'arbre de structure (`/StructTreeRoot`) et de l'alternative
  du logo (`/Alt`) ;
- l'ordre de lecture extrait par `pdftotext` (titre avant le résumé) ;
- le refus d'une couleur de marque sous 4,5:1 avec le texte blanc.

Le contrôle de contraste du gabarit HTML reste actif dans les tests unitaires.
Le test PDF nécessite `RGAA_CHROMIUM` et `pdftotext`; il n'a pas été exécuté
localement, faute de Chromium dans l'environnement de travail. Il est exécuté
par le job CI « PDF marque blanche (Chrome) ».

## Page de revue réelle

La page produit est `GET /review` du routeur `rgaa-api`, derrière le middleware
d'authentification des routes d'audit. Elle rend trois files distinctes (tests
RGAA, contrôles, livrables), une vue détail avec preuve et empreinte, un report
(« revue le … »), l'impact métier, les raccourcis clavier et un formulaire
accessible. Le compte personnel authentifié et le réglage quatre yeux désactivé
par défaut sont affichés ; aucune clé de signature n'est rendue.

Le test `rgaa-api::review::tests::page_contains_three_queues_and_accessibility_contract`
vérifie le rendu réel : langue, titres, empreinte, labels, `aria-live`, erreur
annoncée, raccourcis et réglage quatre yeux. Le rendu a aussi été chargé dans
Chromium headless via `RGAA_CHROMIUM` : axe-core 4.10.2 a trouvé **0 violation**,
l'arbre d'accessibilité contient 149 nœuds, le parcours clavier visible suit
les quatre raccourcis puis le formulaire, et le contraste du texte principal
mesuré est de 15,31:1. Le contrat
`rgaa-mcp/tests/compte_surface.rs` interdit les opérations MCP de
signature/approbation et les primitives de clé.

Le linter statique `rgaa-linter/tests/deliverables.rs` contrôle encore la
maquette historique ; il ne couvre pas une réponse Axum dynamique. Le contrôle
Chromium ci-dessus est une preuve locale du rendu de `/review` ; il n'est pas
encore câblé dans la CI comme test navigateur permanent.

## Maquette obsolète et limites

`docs/wayfinder/prototype/page-revue.PROTOTYPE.html` est conservée comme
référence historique et ne doit pas être utilisée comme page produit. Le rendu
testé est désormais `/review`.

Le branchement persistant des décisions signées et des approbations au stockage
reste à terminer : cette route rend le formulaire et protège la page, mais ne
doit pas être annoncée comme une écriture de décision tant que le handler de
soumission, la vérification HMAC et l'audit navigateur CI ne sont pas câblés.
