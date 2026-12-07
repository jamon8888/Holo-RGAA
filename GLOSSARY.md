# Holo-RGAA

Plateforme d'audit d'accessibilité RGAA 4.1.2 : elle évalue des pages web critère par critère et produit un rapport de conformité.

## Language

### Automatisation des tests

**Test RGAA** :
Une vérification numérotée d'un critère RGAA (ex. 11.8.3). C'est l'unité à laquelle on attribue un niveau d'automatisation, car un même critère mélange souvent des tests de niveaux différents.
_Avoid_ : sous-critère, check

**Niveau d'automatisation** :
Ce qu'une machine peut apporter à un test RGAA. Il prend l'une de trois valeurs : Automatique, Assisté ou Irréductible.
_Avoid_ : automatisabilité, degré de couverture

**Automatique** :
Le niveau d'un test dont la machine rend seule un verdict `fail` ou `pass`, déterministe et accompagné d'une preuve.
_Avoid_ : automatisé, full auto

**Assisté** :
Le niveau d'un test dont la machine collecte la preuve et propose un indice ou un verdict (y compris d'un modèle), sans jamais conclure `pass` sans revue. Le statut rendu est `review`.
_Avoid_ : semi-automatique, aidé

**Irréductible** :
Le niveau d'un test pour lequel rien d'utile ne s'automatise au-delà de l'inventaire. Il est accompagné d'une justification écrite.
_Avoid_ : humain par conception, manuel, impossible

**Famille de preuve** :
Ensemble des tests RGAA qui posent la même question de pertinence sur le même type de preuve, et que la machine traite donc de la même façon : alternative d'image, description détaillée, transcription et sous-titres, audiodescription, résumé et libellé. C'est l'unité à laquelle on calibre.
_Avoid_ : groupe, thème, catégorie

**Calibration** :
Mesure de l'accord d'un modèle avec un étiquetage humain sur une famille de preuve, avec ancres, repère trivial et intervalle de confiance. **Non retenue pour le pilote (décision du 2026-11-21).** Un test Assisté est **calibré** quand sa famille l'est, **non calibré** sinon. Le niveau Assisté ne dépend pas de la calibration ; ce qu'on peut affirmer de sa fiabilité en dépend.
_Avoid_ : validation, évaluation, benchmark

### Alternatives textuelles

**Alternative pertinente** :
Alternative textuelle d'une image informative qui est cohérente et complète à l'égard de deux sources à la fois : ce que l'image montre, et ce que la page dit de l'image. Il lui manque l'une ou l'autre et elle n'est pas pertinente.
_Avoid_ : alternative correcte, bonne alternative, alternative de qualité

**Image de données** :
Image dont l'information tient dans des grandeurs et leur comparaison : histogramme, courbe, camembert, tableau de chiffres, organigramme, frise chronologique, plan coté.
_Avoid_ : graphique, infographie, visualisation

**Complétude** :
Restitution de toutes les grandeurs qu'une image de données porte, et non de la seule tête de classement ni du seul titre. Elle est due y compris quand les mêmes valeurs figurent dans le texte voisin.
_Avoid_ : résumé du graphique, tendance, alternative synthétique

**Cohérence avec le contexte** :
Reprise dans l'alternative du sujet que la page donne à l'image : légende d'une galerie, raison d'être de l'illustration, activité de l'organisation derrière un logo. Elle est due même quand ces mots figurent déjà à côté de l'image.
_Avoid_ : reprise du contexte (le terme suggérait à tort un défaut)

**Identification par le contexte** :
Fait de nommer ce que représente l'image grâce à ce que dit la page (« forêt de Brocéliande », « érable du Japon », « Logo de l'association… »). Cas particulier de la cohérence avec le contexte.
_Avoid_ : —

**Description seule** :
Défaut d'une alternative qui décrit fidèlement ce qui est visible sans reprendre ce que la page dit de l'image. Elle n'est pas pertinente, quelle que soit la qualité de la description.
_Avoid_ : alternative trop descriptive, alternative hors contexte

### Tableaux de données

**Résumé (de tableau)** :
Passage de texte associé à un tableau de données complexe, qui donne des informations sur la **nature et la structure** du tableau. Il n'a pas à restituer le contenu des cellules : celui-ci est porté par l'association des cellules à leurs en-têtes (critères 5.6 et 5.7). Définition reprise mot pour mot du glossaire RGAA 4.1.2.
_Avoid_ : description du tableau, synthèse des données, résumé des chiffres

**Tableau de données complexe** :
Tableau dont les en-têtes ne sont pas répartis uniquement sur la première ligne et/ou la première colonne, ou dont la portée d'un en-tête ne vaut pas pour toute sa ligne ou toute sa colonne. Seul un tel tableau appelle un résumé (critères 5.1 et 5.2) : des cellules fusionnées dans le corps du tableau ne suffisent pas à le rendre complexe.
_Avoid_ : grand tableau, tableau à double entrée, tableau multi-niveaux

### Offre et revue

**Offre Souveraine** :
L'offre dans laquelle aucune donnée du client (code, DOM, captures) ne sort de son infrastructure sans son accord explicite, et qui ne requiert aucun agent d'un éditeur tiers.
_Avoid_ : offre locale, offre on-premise, version gratuite

**Offre Confort** :
L'offre dans laquelle l'audit et la remédiation sont guidés dans les agents du client, avec l'IA fournie et refacturée par nous ; des données partent vers l'éditeur de l'agent et vers le fournisseur du modèle.
_Avoid_ : offre SaaS, offre cloud, offre premium

**Crédit** :
L'unité prépayée qu'un client achète et que chaque appel de modèle débite. Un solde épuisé arrête les appels.
_Avoid_ : jeton, token, quota

**Relecteur** :
La personne authentifiée qui pose une décision de revue sur un test RGAA ou un contrôle, ou une approbation sur un livrable. C'est un rôle : un auditeur, un responsable conformité ou un membre d'agence peut l'endosser.
_Avoid_ : auditeur (persona, pas rôle), validateur, utilisateur

**Décision de revue** :
Le statut qu'un relecteur pose sur un test RGAA ou sur un contrôle (`conforme`, `non conforme`, `non applicable`). Seul un humain en prend une.
_Avoid_ : verdict (réservé à la machine), validation, avis

**Verdict** :
Ce que la machine (règle ou modèle) rend sur un test RGAA ou sur un contrôle. Sur un test ou un contrôle Assisté, il ne sert qu'à ordonner la file de revue.
_Avoid_ : décision, jugement, constat

**Impact utilisateur** :
La gravité qu'une non-conformité fait subir à l'utilisateur : `mineur`, `majeur` ou `bloquant`. C'est le relecteur qui la pose dans sa décision de revue ; une proposition de la machine est affichée comme une proposition et ne devient jamais l'impact retenu (R3).
_Avoid_ : gravité, sévérité, criticité

**Impact métier** :
La gravité qu'un contrôle non conforme fait subir au compte client : `mineur`, `majeur` ou `bloquant`. C'est le relecteur qui la pose ; une proposition de la machine reste une proposition. L'impact utilisateur reste réservé aux tests RGAA.
_Avoid_ : gravité, sévérité, risque, impact utilisateur (réservé aux tests RGAA)

**Approbation** :
La décision par laquelle un relecteur autorise l'envoi d'un livrable précis, identifié par son empreinte, à un compte client. Elle vaut `approuvé` ou `refusé` avec un motif.
_Avoid_ : validation, décision de revue (réservée aux tests et aux contrôles), signature

**Quick win** :
Le drapeau d'une non-conformité dont la correction est simple et rapide au regard de son impact utilisateur. Il est posé par le relecteur avec l'impact utilisateur et sert à trier le rapport et le plan de remédiation, après l'impact.
_Avoid_ : correction facile, quickfix, priorité

### Directive accessibilité européenne (EAA 2019/882)

> Définitions rédigées depuis la directive 2019/882, **à valider juridiquement** (ticket #177).

**Charge disproportionnée** :
Dérogation à une exigence d'accessibilité lorsqu'elle imposerait une charge excessive (art. 14 et annexe VI). Elle se déclare au cas par cas, jamais globalement : dans l'export, une `Derogation` structurée porte le contenu visé, le motif, l'alternative proposée et la date de réexamen. Les quatre champs sont exigés, sinon l'export est refusé.
_Avoid_ : exemption générale, dérogation sans motif

**Conservation (de la documentation technique)** :
Durée pendant laquelle la documentation technique et la déclaration restent disponibles : **5 ans minimum** (champ `conservation`, `debut` + `duree_annees`). Sans rapport avec la revue des packs pays, qui suit un cycle de 12 mois et ne conserve rien.
_Avoid_ : archivage, péremption (réservé à la revue des packs)

**Présomption de conformité** :
Un service conforme à une norme harmonisée (par exemple EN 301 549) ou à ses parties pertinentes, dont la référence a été publiée au *Journal officiel de l’Union européenne*, est présumé conforme aux exigences couvertes par cette norme (art. 15, § 1). Champ `presomption` (`norme` + `reference`), à renseigner seulement si la déclaration s'appuie sur cette norme. C'est une présomption, pas une preuve : elle ne change jamais le statut de conformité calculé.
_Avoid_ : certification, garantie de conformité

### Analyse

**Plugin d'analyse** :
Module qui mesure ou observe une page (contraste, texte dans une image, simulation de daltonisme, transcription, langue…) et en tire des preuves pour un ensemble de tests RGAA, sans jamais rendre de verdict. Il est **natif** quand il est écrit avec une bibliothèque Rust, et **sidecar** quand il pilote un programme externe.
_Avoid_ : plugin (seul, ambigu avec le plugin agent), analyseur, moteur, module IA

**Plugin agent** :
Extension de Claude Code ou de Codex qui guide l'utilisateur (audit, remédiation, revue, rapport) en appelant nos outils. Il présente les preuves, il ne les produit pas.
_Avoid_ : plugin (seul), extension, skill (une skill n'est qu'une partie d'un plugin agent)

**Plugin de domaine** :
Plugin agent consacré à un domaine métier (accessibilité, délivrabilité, sécurité passive…), avec le groupe d'outils du moteur qu'il active. Il sert seul ; le plugin Compte réunit ceux qui sont installés pour un compte client.
_Avoid_ : module, add-on, extension, MCP métier

**Preuve** :
Ce qu'un plugin d'analyse rend sur un sujet (élément, média, page) : des mesures et des artefacts, avec leur portée. Une preuve **mesurée** est un calcul exact sur une entrée fiable ; une preuve **estimée** vient d'un échantillonnage ou d'un modèle et mène toujours à une revue.
_Avoid_ : résultat, finding, constat, verdict

### Comptes clients des agences

**Agence** :
L'organisation cliente de Holo (agence digitale ou ESN) qui suit les actifs de ses propres clients et prospects.
_Avoid_ : client (désigne déjà la cliente de Holo), utilisateur, revendeur

**Compte client** :
Une organisation, cliente ou prospect d'une agence, que cette agence suit, avec l'ensemble de ses actifs.
_Avoid_ : compte (seul, réservé au compte personnel du relecteur), client final, lead

**Compte client suivi** :
Un compte client, prospect ou sous mandat, qui a fait l'objet d'au moins un passage dans le mois calendaire. C'est l'unité dans laquelle se comptent les paliers et la veille revendue.
_Avoid_ : compte actif, site suivi, licence

**Prospect** :
Un compte client sans mandat. Ses actifs ne sont observés que passivement, comme un visiteur les voit.
_Avoid_ : lead, cible

**Mandat** :
L'autorisation écrite par laquelle un compte client permet à son agence d'agir sur ses actifs au-delà de l'observation passive (formulaires, parcours connectés, connecteurs, correctifs).
_Avoid_ : accord, consentement (réservé au RGPD)

**Actif** :
Ce qu'on observe chez un compte client : site, page, domaine, dépôt de code, document, vidéo, assistant conversationnel.
_Avoid_ : ressource, asset, propriété

**Contrôle** :
Une vérification numérotée d'un référentiel autre que le RGAA (délivrabilité, obsolescence, sécurité passive…), appliquée à un actif. Comme un test RGAA, il a un niveau d'automatisation et rend un verdict ; un humain y pose une décision de revue.
_Avoid_ : check, règle, test (réservé au test RGAA), critère

**Catalogue** :
L'ensemble des offres d'une agence, avec leurs unités et leurs fourchettes de prix, validées par elle. C'est la seule source des prix présentés à un compte client.
_Avoid_ : grille tarifaire, offre (une offre n'est qu'une ligne du catalogue)

**Opportunité** :
Une mission qu'une agence peut proposer à un compte client, fondée sur des verdicts Automatiques ou des décisions de revue, et chiffrée dans son catalogue.
_Avoid_ : lead, piste, recommandation, besoin

**Levier** :
La raison d'agir que porte une opportunité : obligation, risque, gain ou dette. Une obligation cite son texte, son état et sa date.
_Avoid_ : argument, motif, urgence

**Proposition de levier** :
Un ajout, une modification ou un retrait de levier, avec la page consultée et sa date, en attente d'une décision humaine. Elle ne change rien au registre publié.
_Avoid_ : brouillon, suggestion, mise à jour (tant qu'elle n'est pas approuvée)

**Brief de compte** :
Le livrable qui réunit, pour un compte client, l'état prouvé de ses actifs, ce qui a changé et les opportunités retenues.
_Avoid_ : rapport (réservé au rapport d'audit), synthèse, fiche compte

**Écart** :
Ce qui a changé sur les actifs d'un compte client entre deux passages.
_Avoid_ : delta, régression (un écart peut être une amélioration), diff

**Compte doré** :
Un compte client fictif, aux défauts connus, qui sert à évaluer les agents : on y attend des verdicts et des opportunités précis.
_Avoid_ : fixture (réservé aux pages de test d'un mécanisme), jeu de test, benchmark

