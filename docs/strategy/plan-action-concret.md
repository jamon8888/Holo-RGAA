# Plan d'action — une équipe d'agents IA au service des agences et ESN

> Statut : recommandation, **version 2** (2026-12-02). Remplace la version « MVP » du même jour : celle-ci
> raisonnait comme en 2015 (entretiens, concierge, 8 contrôles codés à la main, 18 semaines). On est dans l'IA :
> le produit **est** une équipe d'agents, et le rythme de construction est celui d'agents de développement.
> Volets de référence : [socle](socle-audits-metiers-agences-esn.md) · [domaines](domaines-cibles-et-ameliorations.md) ·
> [étude de marché](etude-existant-offres-agences-esn.md) · [métiers](recommandations-metiers-agences.md).
> Fichiers cités vérifiés dans le code le même jour. Durées : estimations.
> **Vocabulaire** : volet d'analyse antérieur aux termes de `GLOSSARY.md` (section « Comptes clients des agences »). Lire « constat » comme *verdict* (machine) ou *décision de revue* (humain), « compte » comme *compte client*. Le document normatif est le [PRD Holo Compte](PRD-holo-compte-agences-esn.md).

## 0. Ce qui change par rapport à la version 1

| Version 1 (MVP classique) | Version 2 (IA d'abord) |
|---|---|
| Le produit produit un **rapport** | Le produit est une **équipe d'agents** qui fait le travail de l'agence : diagnostiquer, chiffrer, proposer, corriger, suivre |
| On code 8 contrôles, puis on élargit en mois | Des **agents couvrent les 14 métiers en quelques semaines** en mode « Assisté » ; on **durcit** ensuite en outils déterministes ce qu'ils répètent |
| Le catalogue d'offres est saisi par l'agence | Un agent le **reconstruit** à partir du site, des références et des devis passés de l'agence ; elle valide |
| Validation par entretiens avant de coder | Validation **en usage** : 3–5 agences partenaires utilisent les agents sur leurs vrais clients dès la semaine 2 |
| Tests unitaires | **Évaluations** : comptes dorés, réponses enregistrées, métriques de preuve et d'hallucination en CI |
| Développement séquentiel | Développement **en parallèle** par agents (un worker par métier) |

Ce qui ne change pas : la **preuve** reste le cœur, les **prix viennent du catalogue de l'agence**, **rien ne part sans
validation humaine**, et les prospects ne sont observés que passivement.

## 1. La thèse

Les modèles génèrent n'importe quel audit, proposition ou e-mail en quelques secondes : la génération ne vaut plus
rien. Ce qui garde de la valeur, c'est la **confiance** : un constat qu'on peut prouver, un chiffre qui vient du vrai
catalogue de l'agence, un engagement qu'un humain a validé. Holo-RGAA a déjà construit la partie la plus difficile :
un moteur de preuves où **le modèle n'a pas le droit de contredire une mesure** (`rgaa-orchestrator/src/merge.rs`).

**Le produit** : une équipe d'agents métiers posée sur ce moteur de preuves. L'agence devient superviseur : ses
agents cartographient chaque compte client, auditent, repèrent les missions, préparent le rendez-vous, rédigent la
proposition, corrigent quand le client a signé, et surveillent chaque mois.

## 2. Architecture cible en six couches

| Couche | Rôle | Existe déjà | À ajouter |
|---|---|---|---|
| **1. Mesure** (outils MCP déterministes) | Les yeux fiables : ce qui est mesuré fait foi | `rgaa-mcp` : `audit_url`, `analyze`, `run_analysis_plugin`, `lint_static`, `remediate`, `verify_fix`, `igt`, `list_criteria`… ; 8 plugins d'analyse locaux (OCR, CLIP, transcription, langue, contraste…) | Capture réseau (faisabilité mesurée sur Obscura 0.2.4), collecteur Domaine (DNS, TLS, en-têtes), collecteur Dépôt |
| **2. Exploration agentique** | Les mains : ce qu'aucun outil ne sait encore faire | Parcours scénarisés `rgaa-obscura/src/guided.rs` ; outils navigateur `rgaa-browser-tools` (arbre d'accessibilité, session) ; skill `visual-remediation` (captures avant/après dans Playwright) | Rien de structurel : les agents utilisent aussi les outils génériques (navigateur, `dig`, `openssl`, `curl`) |
| **3. Mémoire et connaissance** | Ce que l'agent sait du référentiel, du client, de l'agence | RAG du référentiel avec routage déterministe (`rgaa-agent/src/rag/router.rs`), index de crawl, mémoire conversationnelle LanceDB (`rgaa-agent/src/memory/`) | **Mémoire de compte** (actifs, historique des constats, décisions, échanges) et **mémoire d'agence** (catalogue, références, ton, devis passés) |
| **4. Agents métiers** | Le travail | Plugin `rgaa-consultant` : agents `scanner`, `remediation-planner`, `compliance-report-writer`, `verification-reviewer` ; 16 skills (audit, triage, vérification, remédiation visuelle…) | Les agents du §3 |
| **5. Garde-fous** | La confiance | Fusion déterministe (`merge.rs`), « un plugin rend des preuves, jamais un verdict » (R-P1), approbation (`ApprovalState`), citations versionnées (`citations.rs`), mode souverain / clé du client (`LlmMode`, #556), réponses LLM enregistrées pour la CI (`rgaa-holo/src/cassette.rs`) | Contrôleur adverse systématique (§4), prix verrouillés sur le catalogue |
| **6. Surfaces** | Là où l'agence travaille | Serveurs MCP stdio et HTTP, plugin Claude Code, CLI, TUI, API REST, webhooks signés | Paquet pour client agent desktop ; agents planifiés (veille) ; sorties PDF, devis, e-mail, PR |

## 3. L'équipe d'agents

Niveau de départ : **A0** = agent piloté par une skill avec outils génériques, sorties toujours « Assisté » ;
**A1** = étapes clés durcies en outils MCP déterministes ; **A2** = étapes « Assistées » calibrées.

### 3.1 Agents transverses

| Agent | Mission | Entrées | Sorties | Garde-fou | Départ |
|---|---|---|---|---|---|
| **Onboarding agence** | Reconstruire le catalogue et le positionnement de l'agence | Site de l'agence, références, propositions et devis passés, CGV (documents fournis) | `catalogue.toml` brouillon (offres, unités, fourchettes), forces, secteurs | L'agence valide chaque offre et chaque prix avant usage | A0 |
| **Cartographe de compte** | Inventorier les actifs d'un client | Nom, domaine principal | Sites, sous-domaines, documents, vidéos, assistants IA, outils détectés, stack | Prospect : passif uniquement | A0 → A1 |
| **Stratège de compte** | Croiser tous les constats et le contexte (secteur, taille, obligations) | Constats des auditeurs, mémoire de compte, catalogue | Opportunités classées, « pourquoi maintenant », fourchettes **du catalogue** | Pas d'opportunité sans constat prouvé ; prix non modifiables par le modèle | A0 |
| **Commercial** | Préparer la vente | Opportunités validées, mémoire d'agence (ton) | Brief de rendez-vous, proposition, brouillon de devis, e-mail | Envoi uniquement après validation humaine | A0 |
| **Remédiateur** | Exécuter une fois signé | Constats, dépôt ou CMS du client (sous mandat) | Correctifs, aperçus avant/après, PR | Réutilise `remediate` + `verify_fix` + approbation | **A1 existant** (accessibilité), A0 ailleurs |
| **Veille** | Suivre chaque mois | Comptes, historique | Écarts, alertes, rapport mensuel marque blanche | Écarts calculés par `baseline.rs`, pas par le modèle | A0 → A1 |
| **Veille réglementaire** | Tenir à jour les leviers (EAA, NIS2, CRA, AI Act…) | Sources officielles | Fichier de leviers avec texte, état, date, citation | Revue humaine de chaque changement | A0 |
| **Contrôleur** (adverse) | Refuser tout ce qui n'est pas prouvé | Toute sortie destinée au client | Liste des affirmations sans preuve, chiffres hors catalogue, dates périmées | Bloque l'envoi ; extension de `verification-reviewer` | **A1 existant**, à étendre |

### 3.2 Auditeurs de domaine (un par métier d'agence)

| Auditeur | Ce qu'il fait en A0 (dès la semaine 1–2) | Ce qu'on durcit en A1 |
|---|---|---|
| Accessibilité RGAA / EAA | **Existe** (moteur complet) | — |
| Délivrabilité | `dig` SPF / DMARC / MX, interprétation | Collecteur Domaine |
| Sécurité passive | En-têtes, certificat, versions exposées | Collecteur Domaine + capture réseau |
| Obsolescence | Versions de CMS et bibliothèques, comparaison aux fins de vie publiées | Capture réseau + fichier de fins de vie |
| Assistants IA (AI Act art. 50) | Repère le widget, vérifie la mention « vous parlez à une IA », teste quelques échanges sous mandat | Sondes + parcours `guided.rs` |
| Traceurs et consentement | Navigation avant / après acceptation et refus, liste des domaines appelés | Capture réseau + parcours |
| Lisibilité pour les moteurs IA | Compare HTML brut et page rendue, lit `robots.txt` | Crawler sans troncature (`HTML_TRUNCATE_LEN` = 50 000 octets à lever) |
| Performance et éco-conception | Poids, requêtes, formats d'image | Capture réseau ; RGESN en référentiel |
| Design system | Inventaire des couleurs, polices, composants réellement utilisés | Extraction déterministe des styles calculés |
| Vidéo | Sous-titres, transcriptions | **Plugin média existant** |
| Contenu | Obsolescence, doublons, lisibilité | Plugins texte et langue existants |
| UX et parcours | Rejoue les parcours clés sous mandat, signale les frictions | Calibration (A2) |
| ESN : dépôt et CRA | Lit les manifestes, liste dépendances, fins de vie, vulnérabilités connues, ébauche de SBOM | Collecteur Dépôt |
| ESN : plan de compte | Agrège obsolescence, sécurité, conformité ; propose des forfaits | — |

## 4. Les garde-fous IA, non négociables

1. **Toute affirmation adressée au client cite une preuve** : capture, élément, mesure, empreinte, date. Le contrôleur
   bloque sinon.
2. **Une mesure déterministe l'emporte toujours sur le modèle** (règle de `merge.rs`, étendue à tous les domaines).
3. **Les prix viennent du catalogue validé de l'agence** ; le modèle ne peut ni les inventer ni les modifier.
4. **Rien ne sort sans validation humaine** : rapport, devis, e-mail, PR (`ApprovalState`).
5. **Prospect = passif ; client = sous mandat écrit** pour toute action (formulaires, parcours, connecteurs, PR).
6. **Leviers réglementaires datés et cités** ; un texte non promulgué (NIS2 au 2026-12-02) est présenté comme tel.
7. **Souveraineté au choix** : clé du client, modèle local ou fournisseur UE (`LlmMode`).
8. **Pas de promesse de conformité** : un audit partiel ne donne pas de déclaration (règle déjà codée dans `AuditType`).

## 5. Les évaluations remplacent la validation par entretiens

Constat : `plugins/rgaa-consultant/tests/README-eval.md` indique qu'il n'existe **pas encore de harnais d'évaluation
agentique** ; seule une vérification déterministe des skills (`skills-eval.sh`) existe. C'est le premier chantier.

- **Comptes dorés** : 10 à 20 sites de test dans `rgaa-test-corpus`, chacun avec des défauts connus (DMARC absent,
  bibliothèque en fin de vie, traceur avant consentement, assistant IA sans mention, contenu invisible sans
  JavaScript, vidéo sans sous-titres…), les **constats attendus** et les **opportunités attendues** pour un
  catalogue type.
- **Rejeu reproductible** : réponses LLM enregistrées avec `rgaa-holo/src/cassette.rs` (un prompt sans
  enregistrement est une erreur, jamais un appel réel), donc évaluations en CI sans coût ni hasard.
- **Métriques bloquantes en CI** :

| Métrique | Seuil |
|---|---|
| Affirmations client avec preuve | **100 %** |
| Prix issus du catalogue | **100 %** |
| Constats attendus trouvés (rappel) | ≥ 90 % par domaine A1, ≥ 70 % en A0 |
| Constats inventés (faux positifs) | ≤ 5 % |
| Coût en tokens par compte | suivi, alerte si dérive > 20 % |

- **En usage réel** : chaque correction humaine d'une sortie d'agent est enregistrée et devient un cas d'évaluation.

## 6. Le plan par étapes, au rythme de l'IA

Construction **en parallèle par agents de développement** (un worker par auditeur ou par agent, coordonnés comme le
permet déjà l'outillage d'orchestration de l'environnement), revue humaine de chaque PR.

### Étape 1 — Semaines 1 et 2 : l'équipe d'agents en A0, chez de vrais utilisateurs

- **Construire** (skills + agents dans le plugin, aucun nouveau crate) :
  - agents onboarding agence, cartographe, stratège, commercial (brief de rendez-vous), contrôleur étendu ;
  - 5 auditeurs A0 : délivrabilité, sécurité passive, obsolescence, assistants IA, lisibilité pour les moteurs IA
    (en plus de l'accessibilité existante) ;
  - mémoire de compte et d'agence sur la base LanceDB existante (`rgaa-agent/src/memory/`) ;
  - commande `/compte <client>` : cartographie → audits → opportunités → brief de rendez-vous ;
  - 5 premiers comptes dorés + script d'évaluation.
- **Déployer** chez **3 à 5 agences partenaires** dès la fin de la semaine 2, sur leurs vrais clients (sous mandat).
- **Sortie attendue** : un brief de compte complet, prouvé et chiffré, en **moins de 30 minutes** par client.

### Étape 2 — Semaines 3 à 6 : durcir ce qui sert, couvrir le reste

- **Durcissement A1** des étapes les plus utilisées à l'étape 1 (mesuré dans les traces) ; en priorité :
  - capture réseau dans `rgaa-obscura/src/lib.rs` (`analyze`, `capture_analysis_page`), dédupliquée par `requestId` ;
  - collecteur Domaine à côté de `rgaa-spider/src/egress.rs` (garde anti-adresses privées réutilisée) ;
  - outils MCP correspondants dans `rgaa-mcp/src/tools/`.
- **Nouveaux auditeurs A0** : traceurs et consentement, performance / éco-conception, design system, vidéo, contenu.
- **Agent commercial complet** : proposition et brouillon de devis à partir du catalogue validé.
- **Agent de veille planifié** : relance mensuelle (timer système ou agent planifié), écarts par `baseline.rs`,
  rapport marque blanche via `rgaa-report` (PDF existant).
- **Évaluations en CI** sur 15 comptes dorés, seuils du §5 bloquants.
- **Ouverture payante** (prix au §7).

### Étape 3 — Semaines 7 à 12 : ESN, connecteurs, remédiation

- **Pack ESN** : auditeur dépôt et CRA (dépendances, fins de vie, vulnérabilités, SBOM), agent plan de compte,
  transformation des opportunités en **forfaits** à staffer (si l'ESN fournit sa base de compétences, appariement
  avec les consultants disponibles).
- **Connecteurs sous mandat** via API officielles : Search Console, analytics, CRM.
- **Remédiateur étendu** hors accessibilité : configuration (en-têtes, CSP, cache), DNS (SPF / DMARC), montées de
  version, en PR sur le dépôt du client.
- **Référentiels en données** (identifiants qualifiés `rgaa:` / `rgesn:` / `veille:`, périmètres hors enum) puis
  **RGESN** : l'abstraction est maintenant justifiée par plusieurs cas réels.
- **Calibration (A2)** des 3 contrôles « Assistés » les plus utilisés.

### Étape 4 — Mois 4 à 6 : l'agence encode son propre savoir-faire

- **Les agences écrivent leurs propres skills et sidecars** (le mécanisme de sidecars existe :
  `rgaa-analysis/src/sidecar.rs`, `$RGAA_PLUGINS_DIR`) : leur méthode devient un agent réutilisable, et une place de
  marché de skills métiers entre agences devient possible.
- **Benchmark multi-sites** client contre concurrents (nouveau ; `site_comparison.rs` est intra-site).
- **Capturer une fois, évaluer plusieurs référentiels** pour réduire le coût par compte.
- **Application desktop dédiée** seulement si le client agent ne suffit pas pour les tableaux de bord.

### Indicateurs de passage d'une étape à l'autre (mesurés en usage, pas déclarés)

| Indicateur | Seuil pour passer à l'étape suivante |
|---|---|
| Agences actives chaque semaine | 3 → 10 → 30 |
| Briefs de compte produits par agence et par semaine | ≥ 5 |
| Opportunités présentées → devis | ≥ 10 % |
| Sorties corrigées par l'humain avant envoi | en baisse d'une étape à l'autre |
| Seuils d'évaluation du §5 | tenus en CI |

## 7. Économie d'un produit IA

- **Coût** : tokens par compte mesurés dès l'étape 1 (les enregistrements de `cassette.rs` portent durée et
  tokens) ; petits modèles pour le tri, grands pour le jugement ; repli sans appel au modèle quand la connaissance
  est insuffisante (comportement existant de `router.rs`).
- **Clé du client par défaut** (BYOK, palier gratuit admis par #556) : le coût d'inférence n'est pas porté par nous
  pour les agences qui le souhaitent.
- **Prix (hypothèses à tester en usage)** : par **compte client suivi** (et non par utilisateur), avec un palier
  agence de départ autour de **79 à 149 €/mois** ; l'agence revend la veille dans sa maintenance. Côté ESN : par
  portefeuille de comptes.
- **Argument** : une mission signée par trimestre rembourse l'année.

## 8. Ce qui reste valable des volets précédents

Cadre juridique (mandat, prospects passifs, RGPD, art. 323-1), prix issus du catalogue, refus des promesses de
conformité, priorités de domaines (accessibilité, run, délivrabilité, traceurs, assistants IA en tête), et l'idée de
s'intégrer aux outils existants (suites SEO, CMP, CRM) plutôt que de les refaire.

## 9. Les trois actions de cette semaine

1. **Écrire les agents A0** de l'étape 1 dans `rgaa-rs/plugins/rgaa-consultant/` (onboarding, cartographe, stratège,
   commercial, contrôleur étendu, 5 auditeurs) en parallèle, et les faire tourner aujourd'hui sur 5 sites clients réels.
2. **Créer les 5 premiers comptes dorés** et le script d'évaluation (preuves 100 %, prix catalogue 100 %).
3. **Signer 3 agences partenaires** et leur installer le plugin avant la fin de la semaine 2.
