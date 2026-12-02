# EAA en France, AI Act art. 50 et CRA : textes, seuils, dates

> **À faire confirmer par un juriste avant tout usage commercial.**

Recherche du 2026-12-02. Ticket : `tickets/hc-04-research-seuils-eaa-france.md`. Couvre les questions Q8, Q12 et Q13 du PRD `docs/strategy/PRD-holo-compte-agences-esn.md` (§14, §2.2).

## Limite de méthode

- **Légifrance** : lu en direct (version en vigueur affichée au 02/12/2026) via un outil de lecture qui résume la page. Les citations entre guillemets ci-dessous ont été demandées mot pour mot ; le reste est une paraphrase de la page, pas une copie. Une lecture brute (`curl`) renvoie 403.
- **EUR-Lex** : lu en direct dans un navigateur (le texte complet de la page, pas un résumé) : directive 2019/882 (FR), règlement 2024/1689 (FR), règlement 2026/1744 (EN), règlement 2024/2847 (FR et EN), fiche « ALL » du CRA.
- **Non lus (403)** : fiches DGCCRF sur economie.gouv.fr (« Professionnels : vos produits et services doivent être conformes à la directive accessibilité »).
- **Lu sur site officiel** : entreprises.gouv.fr (DGE), page sur les autorités compétentes de l'AI Act (datée du 9 septembre 2025).
- Les chiffres « plus de 10 salariés et plus de 2 M€ » et « jusqu'à 50 000 € » des volets venaient de sources secondaires : ils sont requalifiés en §1.

## 1. EAA en France (Q8)

### Textes de transposition

| Texte | Contenu | Référence |
|---|---|---|
| Loi n° 2023-171 du 9 mars 2023 (DDADUE), **art. 16** | Crée l'art. **L. 412-13** du code de la consommation (obligation, exemption des microentreprises, charge disproportionnée) ; crée l'art. **L. 511-25-1** (agents habilités) ; modifie le code monétaire et financier (L. 133-44, L. 311-14, L. 315-8-1, L. 323-1 et L. 323-2), le CPCE (L. 33-1), le code des transports (L. 1112-1), la loi n° 2005-102 (art. 47 et 48) ; VIII : dispositions transitoires | JORFARTI000047281814 |
| Décret n° 2023-931 du 9 octobre 2023 | Crée les art. **D. 412-49 à D. 412-62** (produits, services, obligations des opérateurs, conformité, charge disproportionnée) et **R. 451-4** (sanctions pénales) du code de la consommation | JORFTEXT000048178349 |
| Arrêté du 9 octobre 2023 (même date) | Exigences d'accessibilité détaillées (renvoi de L. 412-13, I) | non lu |
| Directive (UE) 2019/882 | Art. 3, point 23 (définition de microentreprise), art. 4 § 5 (exemption services), art. 31 et 32 (dates, transitoire) | EUR-Lex, lu |

L. 412-13 (LEGIARTI000047284913) : en vigueur depuis le 11 mars 2023, aucune modification affichée au 02/12/2026.

### Seuils exacts de l'exemption (certain)

L. 412-13, I, dernier alinéa, cité mot pour mot :

> « Les entreprises employant moins de dix personnes qui fournissent des services et dont le chiffre d'affaires annuel n'excède pas deux millions d'euros ou dont le total du bilan n'excède pas deux millions d'euros sont dispensées des exigences d'accessibilité mentionnées au présent article et de toutes les obligations qui y sont liées. »

- **Les critères sont cumulatifs** : effectif **< 10** personnes **et** (CA annuel **≤ 2 M€** **ou** total du bilan **≤ 2 M€**). C'est identique à l'art. 3, point 23 de la directive (« moins de dix personnes et dont le chiffre d'affaires annuel n'excède pas 2 000 000 EUR ou dont le total du bilan annuel n'excède pas 2 000 000 EUR »).
- **Conséquence** : la formule des volets, « plus de 10 salariés et plus de 2 M€ de chiffre d'affaires », est **fausse**. Une entreprise de services est **dans le champ** dès qu'elle a **10 personnes ou plus**, **ou** dès que son CA **et** son bilan dépassent tous deux 2 M€. Exemple : 4 personnes avec 3 M€ de CA et 1 M€ de bilan, exemptée (bilan ≤ 2 M€). 12 personnes avec 500 k€ de CA, dans le champ.
- L'exemption ne vaut **que pour les services**. Une microentreprise qui met des **produits** sur le marché reste soumise aux exigences, avec un allègement documentaire (D. 412-60, II et IV, d'après le résumé de la page du décret).
- **Non précisé dans le texte français** : le mode de calcul de l'effectif (ETP, moyenne annuelle, périmètre du groupe). La directive renvoie à la recommandation 2003/361/CE pour les PME (art. 3, point 24), mais L. 412-13 ne renvoie à rien. **Incertain, à trancher par un juriste.**
- **Autres limites du champ** (L. 412-13, II) : pas d'obligation si la mise en conformité impose une modification fondamentale du service ou une **charge disproportionnée** (critères en annexe de D. 412-60 ; réévaluation au moins tous les cinq ans pour les services, D. 412-60, III). Exception non invocable si l'opérateur a reçu un financement extérieur pour l'accessibilité.
- **Services visés** : liste de D. 412-50 (communications électroniques, accès aux services de médias audiovisuels, transport de voyageurs, services bancaires, **commerce électronique**, d'après le résumé de la page ; les livres numériques relèvent de l'art. 48 de la loi 2005-102). Un site vitrine sans vente en ligne n'est pas listé (déduction de la liste, à confirmer).

### Autorités de contrôle (certain pour le texte, nominations non vérifiées)

L. 511-25-1 (créé par l'art. 16 de la loi 2023-171) ajoute aux agents de la **DGCCRF** (agents de droit commun du code de la consommation) :

- communications électroniques : agents de l'**Arcep** ;
- services de médias audiovisuels : agents de l'**Arcom** ;
- services bancaires : agents de l'**ACPR** et de l'**AMF** (caractère compréhensible des informations) ; agents de la **Banque de France** (identification, signature électronique, sécurité, paiement) ;
- livres numériques et logiciels de lecture : **Arcom** (art. 48 de la loi 2005-102, modifié par l'art. 16).

Par déduction, le commerce électronique relève de la DGCCRF (aucune autorité sectorielle désignée). La fiche DGCCRF qui le confirmerait n'a pas pu être lue (403).

### Sanctions (certain pour la base légale, montant par calcul)

- **Base** : **R. 451-4** du code de la consommation (créé par le décret 2023-931, en vigueur depuis le 11 octobre 2023). Formule exacte : « Est puni de l'amende prévue pour les contraventions de la 5e classe le fait : ». Pour les prestataires de services (10°) : a) fournir un service qui ne respecte pas le 1° de D. 412-57 (conformité aux exigences) ; b) ne pas établir, publier ou conserver les informations du 2° de D. 412-57 (déclaration d'accessibilité du service) ; c) ne pas informer les autorités en cas de non-conformité ; d) ne pas fournir les justificatifs demandés. Récidive : art. 132-11 et 132-15 du code pénal.
- **Montant** : contravention de 5e classe, **1 500 € au plus** (code pénal art. 131-13, 5°), **3 000 €** en récidive lorsque le règlement le prévoit ; personne morale : **quintuple** (art. 131-41), soit **7 500 €** et **15 000 €** en récidive. Ce montant est **un calcul** à partir de ces articles, pas un chiffre écrit dans R. 451-4. Le décompte par manquement (une amende par service, par jour ou par infraction constatée) n'est pas fixé par le texte lu : à confirmer.
- **Les « 50 000 € » des volets ne viennent pas de l'EAA.** Ils viennent de l'**art. 47-1 de la loi 2005-102** (créé par l'ordonnance n° 2023-859 du 6 septembre 2023, en vigueur depuis le 8 septembre 2023) : sanction **prononcée par l'Arcom**, au plus **50 000 €** pour non-respect de l'obligation d'accessibilité de l'art. 47, I, au plus **25 000 €** pour les obligations de l'art. 47, III et IV (déclaration, schéma pluriannuel, mention en page d'accueil) ; nouvelle sanction possible si le manquement persiste six mois après. Ce régime vise les **services de communication au public en ligne** des organismes publics (1° à 3° de l'art. 47, I) et des **entreprises dont le CA dépasse un seuil fixé par décret** (4°), fixé à **250 M€** (décret n° 2019-768, art. 2 ; seuil relu dans la rubrique « Publics concernés » du décret n° 2026-816 du 24 août 2026, l'article 2 lui-même n'a pas été lu en version consolidée). Le décret 2026-816 (en vigueur le 27 août 2026) a abrogé l'art. 8 du décret 2019-768 et réorganisé le suivi : à relire si le régime de l'art. 47 importe.
- Ce sont **deux régimes distincts** : un client e-commerce de 15 personnes relève de L. 412-13 / R. 451-4 (DGCCRF, contravention) ; un client à plus de 250 M€ de CA relève en plus de l'art. 47 / 47-1 (Arcom, jusqu'à 50 000 €).

### Dates et périodes transitoires (certain)

Art. 16, VIII de la loi 2023-171 (résumé de la page Légifrance) et art. 3 du décret 2023-931 :

- **A** : produits mis sur le marché et services fournis **après le 28 juin 2025**.
- **B** : un prestataire peut continuer à fournir ses services avec les produits qu'il utilisait légalement avant cette date, **jusqu'au 28 juin 2030**.
- **C** : contrats de services conclus avant le 28 juin 2025 : exécution sans modification jusqu'à leur terme, **au plus tard le 28 juin 2030**.
- **D** : terminaux en libre-service utilisés avant le 28 juin 2025 : jusqu'à la fin de leur vie économiquement utile, **15 ans au plus** après mise en service (la directive, art. 32 § 2, permettait 20 ans).
- **E** : communications d'urgence (112) : **28 juin 2027**.
- D. 412-50 exclut certains contenus publiés avant le 28 juin 2025 (médias temporels préenregistrés, formats bureautiques, archives).

### Proposition pendante

La proposition de règlement « Public Procurement Act » (COM(2026) 590 du 9 septembre 2026, procédure 2026/0265/COD) prévoit de modifier la directive 2019/882 et le règlement 2024/2847. **Non adoptée** ; contenu des modifications non lu.

## 2. AI Act, article 50 (Q12)

### Date d'application (certain)

- **Règlement (UE) 2024/1689, art. 113** : applicable « à partir du 2 août 2026 », avec des exceptions (chapitres I et II au 2 février 2025, etc.). L'art. 50 (chapitre IV) n'est dans aucune exception : il s'applique au **2 août 2026**.
- **L'omnibus numérique sur l'IA est adopté** : **règlement (UE) 2026/1744 du 8 juillet 2026**, JO L du **24 juillet 2026**, en vigueur le troisième jour suivant sa publication (art. 4), soit le **27 juillet 2026**. Position du Parlement du 16 juin 2026, décision du Conseil du 29 juin 2026.
- **Il ne modifie pas l'art. 50** (aucune disposition « in Article 50 » dans le dispositif) **ni sa date d'application**. Il reporte les obligations des systèmes à haut risque (art. 113, c) : **2 décembre 2027** pour l'annexe III, **2 août 2028** pour l'annexe I).
- **Seule exception, art. 50 § 2** (marquage lisible par machine des contenus de synthèse) : nouvel **art. 111 § 4**, cité mot pour mot : « Providers of AI systems, including general-purpose AI systems, generating synthetic audio, image, video or text content, that have been placed on the market before 2 August 2026 shall take the necessary steps in order to comply with Article 50(2) by 2 December 2026. » (considérant 38 : délai de quatre mois). Ce délai est échu à la date de cette note.
- **Conclusion** : au 2 décembre 2026, **tout l'art. 50 s'applique**, y compris le § 2 pour les systèmes déjà sur le marché.

### Qui est visé (certain)

- **§ 1, fournisseur** : les systèmes destinés à interagir directement avec des personnes physiques sont conçus de sorte que ces personnes soient **informées qu'elles interagissent avec un système d'IA**, sauf si c'est évident pour une personne normalement informée et attentive.
- **§ 2, fournisseur** : marquage lisible par machine des sorties de synthèse (audio, image, vidéo, texte).
- **§ 3, déployeur** : reconnaissance des émotions et catégorisation biométrique, information des personnes exposées.
- **§ 4, déployeur** : hypertrucages (deepfakes), et textes publiés pour informer le public sur des questions d'intérêt public (sauf relecture humaine avec responsabilité éditoriale).
- **§ 5** : information « claire et reconnaissable au plus tard au moment de la première interaction ou de la première exposition », et « conformes aux exigences applicables en matière d'accessibilité ».
- Définitions (art. 3) : **fournisseur** = qui développe ou fait développer un système et le met sur le marché ou en service **sous son propre nom ou sa propre marque** ; **déployeur** = qui utilise un système sous sa propre autorité (hors activité personnelle).

### Ce que doit faire un site qui déploie un assistant conversationnel (interprétation, certitude moyenne)

- L'obligation d'information du § 1 pèse **sur le fournisseur**, pas sur le déployeur. Un site qui intègre le widget d'un prestataire est **déployeur**. Il n'a pas d'obligation propre au titre du § 1, sauf s'il est lui-même fournisseur.
- Il est **fournisseur** s'il a développé ou fait développer l'assistant et le met en service **sous son propre nom ou sa propre marque**. C'est le cas courant d'un assistant développé par une agence et habillé aux couleurs du client : à qualifier compte par compte.
- Le site déployeur reste visé par le **§ 4** s'il publie des textes générés par IA pour informer le public sur des questions d'intérêt public sans relecture éditoriale, ou des hypertrucages.
- Dans les deux cas, la mention doit être **accessible** (§ 5), ce qui rejoint l'EAA et le RGAA.
- **Sanction** (art. 99 § 4, g) : manquement aux obligations de transparence de l'art. 50, jusqu'à **15 M€ ou 3 %** du CA mondial (le plus élevé ; pour les PME, le plus bas, art. 99 § 6). Le régime est fixé par chaque État membre.
- **Autorité française : non désignée par la loi** à la date de la page DGE lue (9 septembre 2025). Schéma proposé « sous réserve de l'acceptation par le Parlement » : DGCCRF et Arcom pour l'art. 50 § 1 et § 2, CNIL pour le § 3, Arcom pour les textes d'intérêt public. Des sources secondaires signalent un projet de loi DDADUE examiné au Sénat en 2025-2026, **adoption non vérifiée**.

## 3. CRA, règlement (UE) 2024/2847 (Q13)

### Définitions (certain, art. 3)

- **1) produit comportant des éléments numériques** : « un produit logiciel ou matériel et ses solutions de traitement de données à distance, y compris les composants logiciels ou matériels mis sur le marché séparément ».
- **2) traitement de données à distance** : traitement à distance dont le logiciel est conçu et développé par le fabricant ou sous sa responsabilité, « et dont l'absence empêcherait le produit comportant des éléments numériques d'exécuter une de ses fonctions ».
- **13) fabricant** : personne qui développe ou fabrique (ou fait concevoir, développer ou fabriquer) des produits comportant des éléments numériques « et les commercialise sous son propre nom ou sa propre marque, à titre onéreux, monétisé ou gratuit ».
- **21) mise sur le marché** : la première mise à disposition sur le marché de l'Union. **22) mise à disposition sur le marché** : la fourniture d'un produit « destiné à être distribué ou utilisé sur le marché de l'Union **dans le cadre d'une activité commerciale**, à titre onéreux ou gratuit ».
- **Champ** (art. 2 § 1) : produits mis à disposition sur le marché dont l'utilisation prévue ou raisonnablement prévisible comprend une connexion directe ou indirecte à un dispositif ou à un réseau.

### SaaS et sites web (certain pour le texte)

- **Considérant 12** : les solutions en nuage ne sont des solutions de traitement de données à distance que si elles répondent à la définition. « Les sites internet qui ne supportent pas la fonctionnalité d'un produit comportant des éléments numériques ou les services en nuage qui ne sont pas conçus et développés sous la responsabilité du fabricant d'un produit comportant des éléments numériques ne relèvent pas du champ d'application du présent règlement. » Le SaaS, le PaaS et l'IaaS relèvent de la directive NIS2 (2022/2555).
- **Considérant 11** : le backend dont a besoin une application mobile (API, base de données) développé par le fabricant est une solution de traitement de données à distance, **dans le champ**.
- **Conséquence** : un **site web** ou un **SaaS pur** (sans logiciel installé chez l'utilisateur) **n'est pas dans le champ du CRA**. Une **application mobile ou de bureau, un agent, un SDK ou une bibliothèque** distribués, avec leur backend, **y sont**.

### Développement sur mesure pour un seul client (interprétation, certitude faible à moyenne)

- Le texte **n'exclut pas expressément** le logiciel sur mesure. Il le **suppose dans le champ** : considérant 64 et annexe I, partie I, 2) b) et partie II, 8) permettent de déroger à la configuration sécurisée par défaut et à la gratuité des mises à jour « en ce qui concerne un produit sur mesure » destiné à « un utilisateur professionnel particulier », par accord contractuel.
- Le critère décisif est la **mise à disposition sur le marché dans le cadre d'une activité commerciale** (considérant 15 : prix, monétisation, etc.) et **la marque** sous laquelle le produit est commercialisé (définition du fabricant).
- **Usage propre** : seul le considérant 16 dit qu'un produit développé « par une entité de l'administration publique exclusivement pour son propre usage » n'est pas mis à disposition sur le marché. Le texte ne dit rien de l'usage propre d'une entreprise privée.
- **Lecture pour une ESN** (à confirmer par un juriste) :
  - l'ESN livre une application **sous le nom ou la marque du client**, qui la distribue à ses propres utilisateurs (application mobile, logiciel installé) : le **client est fabricant**, l'ESN est le prestataire qui « fait développer » ;
  - l'ESN commercialise **son propre progiciel** ou composant : l'**ESN est fabricante** ;
  - l'outil est interne au client, ou c'est un site ou un SaaS pur : **probablement hors champ**. Pour l'outil interne d'une entreprise privée, le texte ne tranche pas.
- D'éventuelles lignes directrices de la Commission sur le champ du CRA n'ont **pas été recherchées** : à faire avant de figer F-AUD-13.

### Dates (certain, art. 71 § 2 et art. 69)

- **11 juin 2026** : chapitre IV (organismes notifiés, art. 35 à 51).
- **11 septembre 2026** : **art. 14** (signalement des vulnérabilités activement exploitées et des incidents graves). Selon l'art. 69 § 3 (version EN), il s'applique aussi aux produits mis sur le marché **avant** le 11 décembre 2027. La version FR lue dit « mis sur le marché le 11 décembre 2027 », probablement une erreur de traduction : la fiche EUR-Lex liste deux rectificatifs FR (32024R2847R(03) et R(06)), non lus.
- **11 décembre 2027** : application générale. Les produits mis sur le marché avant cette date n'y sont soumis qu'en cas de **modification substantielle** (art. 69 § 2).
- **Modifications** : la fiche EUR-Lex liste 32025R0327 (modifie les art. 31 et 32 à partir du 26 mars 2027), 32025R1535 et le règlement délégué 32026R0881 (sur le report de diffusion des signalements, art. 14 § 9, d'après des sources secondaires). **Aucune ne modifie les dates de l'art. 71** d'après la fiche. Contenu non lu en détail. Proposition pendante : COM(2026) 590 (voir §1).
- L'« SBOM au 11 décembre 2027 » du PRD §2.2 correspond à l'application générale (annexe I, partie II, documentation des composants). Le mot « SBOM » n'a pas été vérifié dans l'annexe.

## 4. Conséquences pour le PRD

- **DC-2** : la formulation « microentreprises de services exemptées » est juste. Le test du champ s'écrit : *service listé à D. 412-50* **et non** (effectif < 10 **et** (CA ≤ 2 M€ **ou** bilan ≤ 2 M€)). Il faut l'effectif **et** au moins un des deux chiffres financiers pour exclure un compte : un seul indicateur ne suffit pas. Un site vitrine sans vente en ligne n'est probablement pas un service visé par l'EAA : DC-2 doit cibler les comptes **e-commerce, banque, transport, télécoms et médias**.
- **R13 / F-LEV-1** : le registre doit porter **deux leviers d'accessibilité distincts** : (a) EAA, L. 412-13 et R. 451-4, DGCCRF ou autorité sectorielle, contravention de 5e classe (7 500 € pour une personne morale, par calcul) ; (b) art. 47 et 47-1 de la loi 2005-102, Arcom, jusqu'à 50 000 €, organismes publics et entreprises au-delà de 250 M€ de CA. Le « jusqu'à 50 000 € » rattaché à l'EAA doit être retiré. AI Act art. 50 : état « en vigueur depuis le 2 août 2026 ; omnibus 2026/1744 adopté, sans report de l'art. 50 ; autorité française non désignée ». CRA : « art. 14 en vigueur le 11 septembre 2026 ; application générale le 11 décembre 2027 ». Chaque levier porte la mention « revue juriste en attente » jusqu'à la revue humaine.
- **F-AUD-5** (assistants IA) : la « mention IA visible » est une obligation du **fournisseur** (art. 50 § 1), en vigueur. Le contrôle doit qualifier le rôle (widget d'un prestataire, donc déployeur ; assistant à la marque du client, donc fournisseur probable) avant de présenter l'absence de mention comme un manquement du compte. L'« accessibilité du widget » a une base légale double : art. 50 § 5 et EAA si le service est visé.
- **F-AUD-13** : la qualification CRA doit d'abord exclure les **sites web et SaaS purs** (considérant 12), puis distinguer : produit distribué sous la marque du client (le client est fabricant), progiciel de l'ESN (l'ESN est fabricante), outil interne d'entreprise privée (non tranché). L'inventaire de dépôt doit donc relever le **mode de distribution** (installé, mobile, bibliothèque, ou servi en ligne seulement) et la **marque** sous laquelle le produit est distribué.
- **F-ESN-1** : le levier CRA vaut **maintenant** pour le signalement (art. 14, depuis le 11 septembre 2026, y compris pour les produits déjà sur le marché) et à partir du 11 décembre 2027 pour le reste. Pas de levier CRA sur un compte dont le livrable est un site ou un SaaS. Levier AI Act : en vigueur, pas « à venir ». Levier EAA : seulement sur les comptes dans le champ (voir DC-2).
- **§2.2 du PRD** : « date d'application du 2 août 2026 à revérifier » peut devenir « en vigueur depuis le 2 août 2026, non reportée par le règlement 2026/1744 (art. 50 § 2 : 2 décembre 2026 pour les systèmes déjà sur le marché) ».

## 5. Incertitudes restantes

- Calcul de l'effectif (< 10 personnes) en droit français : non défini par L. 412-13.
- Arrêté du 9 octobre 2023 et texte intégral de D. 412-50 et D. 412-60 : lus par résumé, pas mot pour mot.
- Mode de décompte des contraventions (par service, par manquement) et existence éventuelle d'amendes administratives DGCCRF en plus de R. 451-4 : non vérifiés.
- Fiches DGCCRF : 403.
- Désignation française des autorités de l'AI Act : loi non vérifiée.
- CRA : lignes directrices de la Commission sur le champ, rectificatifs FR et contenu de 32025R1535 et 32026R0881 non lus.
- Décret 2019-768, art. 2 (seuil de 250 M€) : lu indirectement.
