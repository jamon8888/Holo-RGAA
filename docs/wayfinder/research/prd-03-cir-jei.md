# prd-03 - CIR et JEI : règles applicables en 2026

Règles générales, pas un avis personnalisé. Recherche faite le 2026-11-24, sans donnée du projet.
Légende : [V] lu sur la page BOFiP/officielle ; [R] relayé par un résumé de recherche, non relu en texte intégral ; [?] incertain.

## 1. Synthèse pour corriger le modèle de projection (v3 : 30 % x 70 %, expert RGAA inclus, encaissé l'année même)

1. Taux : 30 % jusqu'à 100 M€ de dépenses, 5 % au-delà [R, BOI-BIC-RICI-10-10-30-10 version 2025-08-13]. Le 30 % est correct à l'échelle d'une PME.
2. Assiette : le "70 % des dépenses techniques" n'a pas de base réglementaire trouvée. L'assiette est un empilement : personnel de recherche éligible (au prorata du temps R&D réel) + forfait de fonctionnement de 40 % de ce personnel (43 % avant le 15/02/2025) + sous-traitance agréée + autres postes, moins subventions publiques [V LF 2025]. Ordre de grandeur : 1 € de salaire+charges R&D donne 1,40 € d'assiette, soit 0,42 € de CIR. Les amortissements, brevets et veille ne sont plus dans l'assiette depuis le 15/02/2025 [V].
3. "Expert RGAA compris" : à corriger. Un expert salarié n'est éligible que s'il est chercheur/technicien affecté directement à une opération de R&D. Un expert externe n'est éligible que s'il est agréé par le ministre de la Recherche (voir 4).
4. Encaissement "la même année" : à corriger. Le CIR de l'année N s'impute sur l'IS dû, et pour une PME UE le solde est remboursé sur demande (relevé de solde 2572-SD) après la clôture et le dépôt, donc en N+1 au plus tôt. Sinon : créance utilisable 3 ans puis remboursée.
5. JEI : le seuil est de 20 % de charges déductibles en R&D (15 % avant le 01/03/2025) [V]. Les avantages fiscaux et sociaux dépendent de la date de création (voir 6).

## 2. CIR : taux et assiette

- Taux de droit commun 30 % (tranche <= 100 M€), 5 % au-delà ; 50 % en DOM [R, BOI-BIC-RICI-10-10-30-10].
- Le CIR est calculé sur les dépenses de l'année civile, nettes des subventions publiques reçues pour ces recherches. LF 2025 art. 58 précise que "subvention" couvre aussi les aides de personnes privées chargées d'une mission de service public (en vigueur pour dépenses exposées à partir du 15/02/2025) [V, BOFiP ACTU-2025-00105].
- LF 2025 (loi 2025-127 du 14/02/2025, art. 55, dépenses exposées dès le 15/02/2025) [V] :
  - forfait de fonctionnement du personnel : 43 % -> 40 % ;
  - suppression du doublement "jeunes docteurs" ;
  - sortie de l'assiette : amortissements, frais de brevets, veille technologique.
- Le CII (innovation) passe de 30 % à 20 % pour les dépenses 2025 et est prorogé jusqu'au 31/12/2027 [V]. Il ne s'applique pas au CIR.
- Aucune modification du CIR par la LF 2026 (loi 2026-103) trouvée dans les pages lues ; non démontré exhaustivement [?].

## 3. Éligibilité des activités

- Le CIR couvre recherche fondamentale, recherche appliquée et développement expérimental (référentiel Frascati : nouveauté, créativité, incertitude, démarche systématique, transférabilité) [R, BOI-BIC-RICI-10-10-10-20].
- Critère décisif : un verrou scientifique ou technique réel (nouveauté non négligeable + incertitude levée). Si une solution existante et exploitable contourne le problème, c'est de l'ingénierie, non éligible [R, BOI-BIC-RICI-10-10-10-25 éd. 2025].
- Logiciel : la conception relève de la R&D si l'opération l'est ; programmation et tests ne sont retenus que rattachés à cette phase ; les applications sans originalité par rapport au savoir-faire courant, la production et la mise à disposition sont exclues [R].
- Application au projet : un produit d'audit RGAA assemblant des briques existantes (axe-core, API LLM) est probablement hors champ ; seules des opérations cernées avec verrou documenté (par exemple fiabilité d'un juge LLM sur critères RGAA) peuvent l'être. À justifier par opération ; un rescrit ou une pré-analyse est le moyen de sécuriser [?].

## 4. Dépenses de personnel et sous-traitance

Personnel [V, BOI-BIC-RICI-10-10-20-20 éd. 2021-07-13 ; la version en vigueur peut différer, notamment sur jeunes docteurs, supprimés] :
- Éligibles : chercheurs (niveau master en principe, ou expérience équivalente) et techniciens de recherche, affectés directement et exclusivement à la R&D, au prorata du temps réel passé (estimation non admise, donc suivi du temps nécessaire).
- Rémunération retenue : salaires, primes, avantages, charges sociales obligatoires, intéressement/participation. Exclus : impôts et taxes sur salaires, charges sans bénéfice direct.
- Dirigeants : seule la part de rémunération liée à la recherche, pour une société ; pour entreprise individuelle ou société de personnes, rémunération de l'exploitant exclue, forfait possible.
- Fonctions support (administratif, juridique, commercial, qualité...) exclues, couvertes par le forfait de fonctionnement.
- Étiqueteurs de calibration / double étiquetage humain : éligibles seulement s'ils sont techniciens de recherche affectés à l'opération (préparation d'un corpus de vérité terrain pour valider une hypothèse). Du simple étiquetage de production est connexe, non éligible. Non tranché par une source ; [?].

Sous-traitance (dépenses externalisées) [V, BOI-BIC-RICI-10-10-20-30 éd. 2023-04-13] :
- Depuis le 01/01/2022, les organismes de recherche et experts scientifiques ou techniques privés doivent détenir un agrément du ministre chargé de la recherche pour que le donneur d'ordre les compte. Un prestataire non agréé n'ouvre pas droit.
- Dépenses auprès d'organismes privés agréés : plafonnées à 3 fois les autres dépenses de R&D éligibles de l'entreprise ; sans R&D interne, rien n'est déductible.
- Plafond annuel 10 M€, ramené à 2 M€ en cas de lien de dépendance (inclus dans les 10 M€). Le doublement des montants confiés à des organismes publics a pris fin le 31/12/2021.
- Le travail doit être réalisé par l'organisme choisi (sous-traitance en cascade seulement vers des organismes eux-mêmes éligibles).
- Un expert RGAA indépendant (freelance, cabinet) n'est donc éligible que s'il est agréé ; l'expert RGAA salarié affecté à la R&D l'est comme technicien/chercheur ; s'il évalue la conformité d'un client (activité d'audit), c'est de la production, non éligible.

## 5. Décalage d'encaissement

- Imputation sur l'IS de l'exercice (en pratique, au paiement du solde, N+1 pour un exercice calé sur l'année civile) [V, BOI-BIC-RICI-10-10-50 §1].
- Excédent : créance sur l'État utilisable 3 ans, remboursée à l'issue [V §500-520].
- Remboursement immédiat de l'excédent : PME au sens UE (< 250 salariés et CA <= 50 M€ ou bilan <= 43 M€, appréciés sur deux exercices consécutifs), JEI, entreprises nouvelles (année de création et 4 suivantes, sous conditions), entreprises en procédure collective [V §30-480]. Demande par relevé de solde 2572-SD (PME) [V §160].
- Délai de traitement de l'administration : non fixé dans le BOFiP ; plusieurs semaines à mois selon la pratique, chiffre non sourcé [?].
- Conséquence modèle : le CIR de l'année N est un produit de trésorerie en N+1 (au mieux). Un financement relais par cession de créance (certificat 2574-SD) est possible [V §560-580].

## 6. JEI

Conditions cumulatives, appréciées exercice par exercice [V, BOI-BIC-CHAMP-80-20-20-10, version 2026-04-15] :
- Moins de 250 salariés ; CA < 50 M€ ou bilan < 43 M€.
- Moins de 8 ans (entreprises créées depuis le 01/01/2023 ; règles transitoires pour 2011-2022).
- Dépenses de recherche >= 20 % des charges fiscalement déductibles (15 % avant le 01/03/2025). Dépenses retenues : personnel de recherche, amortissements, fonctionnement (forfaits 75 % et 40 %), sous-traitance agréée, etc.
- Capital détenu à >= 50 % par des personnes physiques ou structures admises ; indépendance (art. 39, 12 CGI).
- Activité réellement nouvelle (pas de reprise ni restructuration).
- Variantes : JEC (5 à 20 % de R&D, croissance d'effectif) ; JEII, créée par LF 2026 art. 23 (5 à 20 % de R&D + critère ESS/ESUS), pour exercices clos depuis le 21/02/2026, abrogée au 01/01/2029 [V].

Avantages :
- Impôt sur les bénéfices : exonération 100 % puis 50 % l'année bénéficiaire suivante, mais uniquement pour JEI/JEC créées jusqu'au 31/12/2025 [V, impots.gouv.fr "aides hors zonage"].
- CFE et taxe foncière : exonération facultative, 7 ans, sur délibération locale ; prorogée jusqu'au 31/12/2028 [V LF 2026 art. 40].
- Cotisations patronales : exonération sur la part de salaire < 4,5 SMIC, plafond de 5 PASS par établissement et par an, 7 ans, non cumulable avec une autre exonération ou aide à l'emploi pour le même salarié [R, URSSAF]. Salariés visés (R&D, direction, techniciens, etc.) non relus [?]. Les pages URSSAF consultées ne montrent aucune prorogation de ce volet au-delà des entreprises créées au 31/12/2025 ; un décret n° 2026-261 du 08/04/2026 touche l'art. L. 241-10 CSS (autre exonération), pertinence non vérifiée [?].
- Le CIR est cumulable avec le statut JEI et le remboursement immédiat est ouvert aux JEI [V]. Le cumul avec d'autres aides publiques réduit l'assiette du CIR (subventions déduites).
- Inférence à valider : si l'entreprise a été créée en 2026 ou après, l'exonération d'IS et probablement l'exonération sociale JEI ne s'appliquent plus ; il reste JEI pour les impôts locaux et le remboursement immédiat. Date de création à croiser avec les textes avant de modéliser [?].

## 7. Incertitudes et vérifications avant de chiffrer

- Forfait de fonctionnement 2026 (40 % supposé inchangé), taux 30 % en LF 2026 : non confirmés sur la version BOFiP 2026 elle-même.
- Page BOFiP personnel lue en version 2021 ; la version en vigueur (2025+) peut différer.
- Régime social JEI après 2025 : pas de source primaire lisible (le site URSSAF a refusé les requêtes pendant la recherche).
- Éligibilité du double étiquetage et de la calibration d'un juge LLM : pas de doctrine spécifique trouvée ; c'est une question de fait.
- Guide CIR du ministère de la Recherche (enseignement-sup-recherche.gouv.fr) : non retrouvé par la recherche ; non lu.
- Plafond de cumul d'aides d'État (de minimis, règlement 2023/2831) cité pour le CIC et non pour le CIR ; pas d'incidence démontrée ici.
- Les résumés de recherche ont servi de pistes ; les points marqués [R] doivent être relus sur la page citée.

## Sources

- BOFiP, BOI-BIC-RICI-10-10-20-20 (personnel) : https://bofip.impots.gouv.fr/bofip/6498-PGP.html/identifiant%3DBOI-BIC-RICI-10-10-20-20-20210713
- BOFiP, BOI-BIC-RICI-10-10-20-30 (dépenses externalisées) : https://bofip.impots.gouv.fr/bofip/6504-PGP.html/identifiant=BOI-BIC-RICI-10-10-20-30-20230413
- BOFiP, BOI-BIC-RICI-10-10-30-10 (taux) : https://bofip.impots.gouv.fr/bofip/6483-PGP.html/identifiant=BOI-BIC-RICI-10-10-30-10-20250813
- BOFiP, BOI-BIC-RICI-10-10-50 (utilisation du CIR, remboursement) : https://bofip.impots.gouv.fr/bofip/4669-PGP.html
- BOFiP, BOI-BIC-RICI-10-10-10-25 / -20 (activités éligibles) : https://bofip.impots.gouv.fr/bofip/13206-PGP.html/identifiant=BOI-BIC-RICI-10-10-10-25-20250813
- BOFiP ACTU-2025-00105 (LF 2025) : https://bofip.impots.gouv.fr/bofip/14709-PGP.html/ACTU-2025-00105
- BOFiP ACTU-2026-00067 (LF 2026, JEII) : https://bofip.impots.gouv.fr/bofip/15020-PGP.html/ACTU-2026-00067
- BOFiP, BOI-BIC-CHAMP-80-20-20-10 (conditions JEI) : https://bofip.impots.gouv.fr/bofip/5356-PGP.html/identifiant=BOI-BIC-CHAMP-80-20-20-10-20260415
- impots.gouv.fr, aides hors zonage : https://www.impots.gouv.fr/professionnel/les-aides-hors-zonage
- URSSAF, JEI : https://www.urssaf.fr/accueil/employeur/beneficier-exonerations/exonerations-secteur-activite/jeunes-entreprises-innovantes.html
