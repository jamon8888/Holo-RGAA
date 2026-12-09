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

## Page de revue

Le test `rgaa-linter/tests/deliverables.rs` exécute le moteur de contrôles HTML
du dépôt sur la maquette et confirme qu'elle ne contient aucun défaut détectable
par ses quatre familles de règles (alternative d'image, nom de bouton, nom de
lien, libellé de champ). Cela ne vaut pas audit complet : le linter statique ne
calcule pas l'arbre d'accessibilité, le contraste, le clavier ni la structure
exposée par le navigateur.

## Ce qui manque pour V-1

La vraie page à trois files reste à construire :

1. un rendu produit branché aux données et à l'authentification du relecteur ;
2. les files distinctes tests RGAA, contrôles et livrables, avec tri par
   priorité ;
3. une vue détail et les raccourcis communs, avec décision et approbation
   séparées pour les trois cibles ;
4. le branchement aux signatures, empreintes et portes serveur V-2 à V-6.

La maquette ne couvre donc pas V-1 et ne doit pas être présentée comme la page
de revue du produit.
