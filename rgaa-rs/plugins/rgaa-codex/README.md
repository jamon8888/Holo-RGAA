# Plugin RGAA pour Codex

Ce plugin apporte à Codex les parcours d’audit RGAA déjà disponibles dans le
plugin Claude Code. Il réutilise `rgaa-mcp` et le moteur Rust du dépôt : il ne
duplique pas les règles d’audit.

## Contenu

- Skills : audit, triage, remédiation, vérification, rapport, test guidé et
  référence des critères, plus les huit skills de preuves d'analyse (contraste,
  daltonisme, images, medias, mouvement, langue, structure, pertinence). Ces
  derniers appellent `list_analysis_plugins` puis `run_analysis_plugin`, et ne
  jamais écrivent de statut (R7) : la décision revient au relecteur (D2).
- Serveur MCP local `rgaa-mcp`, qui expose les outils décrits ci-dessous.
- Aucune modification automatique du code : les propositions de remédiation
  restent soumises à l’approbation explicite de l’utilisateur.

## Installation depuis ce dépôt

1. Installer et compiler les binaires depuis la racine du dépôt :

   ```bash
   cargo install --path rgaa-rs/crates/rgaa-mcp
   cargo install --path rgaa-rs/crates/rgaa-cli
   ```

   Le binaire `rgaa-mcp` doit être disponible dans le `PATH` de Codex. Le CLI
   `rgaa` est facultatif et sert de solution de repli pour les opérations de
   rapport.

2. Ajouter ce dépôt comme marketplace locale Codex :

```bash
codex plugin marketplace add .
codex plugin marketplace list
```

3. Dans Codex desktop, ouvrir le répertoire des plugins, sélectionner la
   marketplace `holo-rgaa-codex`, puis installer `rgaa-accessibility-codex`.
   Redémarrer l’application après les modifications locales du plugin.

Le fichier `.agents/plugins/marketplace.json` à la racine du dépôt est la
source de découverte du plugin.

## Outils MCP

Le serveur enregistre actuellement ces 22 outils :

| Outil | Rôle |
|---|---|
| `analyze` | Analyse détaillée d’une URL, par critère, avec preuves et statuts. |
| `audit_url` | Audit de site ; renvoie un résumé et les URLs échantillonnées. |
| `get_audit_result` | Relit un audit sauvegardé à partir de son identifiant. |
| `list_audits` | Liste les résumés d’audit sauvegardés, du plus récent au plus ancien, avec pagination (`limit` plafonné à 200, `offset`). |
| `get_test_methodology` | Renvoie la méthode de test RGAA officielle d'une clé de test (ex. `1.2.3`). |
| `lint_static` | Première vérification statique de HTML, JSX/TSX et Vue, sans verdict de conformité. |
| `list_analysis_plugins` | Liste les plugins d'analyse compilés, leurs tests, modèles et présence en cache. |
| `list_criteria` | Liste les 106 critères RGAA et leur classification. |
| `remediate` | Génère des propositions de correction pour 1 à 25 problèmes. |
| `run_analysis_plugin` | Exécute un plugin d'analyse et renvoie ses `Preuve` — aucun statut, aucun verdict (R7). |
| `source_map` | Recherche les emplacements source probables d’observations navigateur. |
| `verify_fix` | Compare une nouvelle analyse avec un audit de référence. |
| `igt` | Test guidé clavier historique ; préférer `analyze` avec `config.igt_tools: ["keyboard"]`. |
| `compte_list` | Liste les comptes d'agence ; `limit` va de 1 à 500 (défaut 100), `offset` jusqu'à 1 000 000 (défaut 0) (`limit: Option<u32>`, `offset: Option<u32>`). |
| `compte_get` | Lit un compte, son statut et la présence d'un mandat (`id: String`). |
| `compte_create` | Crée un compte en tant que prospect (`nom: String`) ; sa conversion en client reste une action humaine. |
| `compte_add_asset` | Ajoute un actif URL, domaine ou dépôt (`compte_id: String`, `type_actif: String`, `valeur: String`). |
| `compte_import` | Importe jusqu'à 1 000 comptes depuis une liste d'URLs ou un CSV à colonne `url` (`urls: Option<Vec<String>>`, `csv: Option<String>` ; un seul des deux). |
| `compte_brief` | Produit un brief Markdown déterministe à partir du compte, des observations structurées et de références (`regle_id`, actif, preuves) évaluées depuis le catalogue de l’instance ; les champs offre, prix et validation fournis par l’appelant sont refusés (`CompteBriefInput -> String`). |
| `compte_proposer_levier` | Dépose une proposition de levier (ajout, modification, retrait) en attente de revue humaine ; ne modifie jamais le registre publié (`CompteProposerLevierInput -> CompteProposerLevierResponse`). |
| `compte_proposer_recherche` | Propose un plan Auto Research avec une estimation de coût déterministe et une période de 28 jours ; la proposition n’est pas persistée et nécessite l’approbation d’un relecteur humain. |
| `compte_demander_validation` | Crée une demande de validation humaine en attente (`CompteDemanderValidationInput -> CompteDemanderValidationResponse`). |
| `compte_proposer_recherche` | Propose un plan Auto Research avec une estimation de coût déterministe (`RGAA_RESEARCH_COUT_PAR_PAGE`) et la période finalisée à 28 jours ; ne l'approuve jamais et ne le persiste pas encore (`CompteProposerRechercheInput -> CompteProposerRechercheResponse`, licence `Feature::Research`). |
| `compte_proposer_recherche` | Propose un plan Auto Research avec une estimation de coût déterministe (`RGAA_RESEARCH_COUT_PAR_PAGE`) et la période 28 jours finalisée à J-3 ; n'approuve jamais et ne persiste pas encore (licence `Feature::Research`) (`CompteProposerRechercheInput -> CompteProposerRechercheResponse`). |

Les outils Compte requièrent une instance configurée avec `RGAA_COMPTE_BASE_URL`
et `RGAA_COMPTE_API_KEY`. Aucun outil ne crée de mandat ni ne met fin au suivi :
ce sont des actions humaines (R12/F-CPT-2).

`audit_url` ne fournit qu’un résumé de site. Pour le détail par critère,
appeler `analyze` sur les URLs de `sampled_page_urls`. Les résultats
`NeedsReview` nécessitent une revue humaine ; une erreur ou une analyse
incomplète ne constitue jamais une réussite.

## Utilisation des skills

Les skills sont proposés automatiquement lorsque la demande correspond à leur
description. On peut aussi sélectionner le skill concerné dans l’interface
Codex.

Exemples :

- « Audite https://exemple.fr selon le RGAA »
- « Priorise les problèmes de cet audit »
- « Propose des corrections pour ces constats, sans les appliquer »
- « Vérifie les fichiers corrigés contre l’audit de référence »
- « Explique le critère RGAA 1.1 »
- « Présente les preuves de contraste de https://exemple.fr (/rgaa:contraste) »
- « Montre les images répétées et leur OCR (/rgaa:images) »

## Vérification du paquet

Depuis la racine du dépôt :

```bash
bash rgaa-rs/plugins/rgaa-codex/tests/plugin-contract.sh
```

Ce contrôle vérifie le manifeste, la configuration MCP, l’entrée marketplace et
la présence des quinze skills (dont les huit skills de preuves d'analyse).
