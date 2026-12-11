use crate::server::McpFailure;
use chrono::Utc;
use rgaa_connecteurs::{Periode, LIGNES_PAR_PAGE_MAX};
use rgaa_research::{estimer, Estimation, EtatPlan, PlanRecherche};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, path::Path};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const MAX_IMPORT_BYTES: usize = 1_048_576;
const MAX_IMPORT_ROWS: usize = 1_000;

fn compte_configuration_error() -> McpFailure {
    McpFailure::unsupported(
        "compte instance is not configured; set RGAA_COMPTE_BASE_URL and RGAA_COMPTE_API_KEY",
    )
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CompteListInput {
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CompteGetInput {
    pub id: String,
}
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CompteCreateInput {
    pub nom: String,
}
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CompteAddAssetInput {
    pub compte_id: String,
    pub type_actif: String,
    pub valeur: String,
}
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CompteImportInput {
    pub urls: Option<Vec<String>>,
    pub csv: Option<String>,
}
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CompteBriefInput {
    pub compte_id: String,
    pub actifs: Vec<String>,
    pub passage_courant: BriefPassageInput,
    pub passage_precedent: Option<BriefPassageInput>,
    pub opportunites: Vec<BriefOpportunityReference>,
    pub date: String,
}
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BriefPassageInput {
    pub date: String,
    pub constats: Vec<BriefConstatInput>,
}
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BriefConstatInput {
    pub actif: String,
    pub sujet: String,
    pub description: String,
    pub empreinte_preuve: Option<String>,
}
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
/// Référence caller à une règle, un actif de compte et des empreintes de preuve.
/// Les empreintes sont fournies par l’appelant et ne sont pas vérifiées par le moteur.
pub struct BriefOpportunityReference {
    /// Identifiant exact d’une règle du catalogue de l’instance.
    pub regle_id: String,
    /// Valeur d’un actif déjà rattaché au compte Compte.
    pub actif: String,
    /// Empreintes SHA-256 fournies par l’appelant, sans vérification de provenance.
    pub preuves: Vec<String>,
}

/// Bound on undecided proposals, so that a looping agent cannot fill the disk.
const MAX_PENDING_PROPOSALS: usize = 100;

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LevierOperation {
    Ajout,
    Modification,
    Retrait,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LevierContenuInput {
    pub texte: String,
    pub etat: String,
    /// Date du texte, au format AAAA-MM-JJ.
    pub date: String,
    pub source: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CompteProposerLevierInput {
    pub operation: LevierOperation,
    pub levier_id: String,
    /// Obligatoire pour un ajout ou une modification, interdit pour un retrait.
    pub contenu: Option<LevierContenuInput>,
    /// Page consultée qui motive la proposition.
    pub source_url: String,
    /// Date de consultation de cette page, au format AAAA-MM-JJ.
    pub consulte_le: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct CompteProposerLevierResponse {
    pub proposition_id: String,
    pub statut: String,
    pub diff: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CompteClientInput {
    pub compte_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AuditerCompteClientInput {
    pub compte_id: String,
    #[serde(default)]
    pub groupes: Vec<String>,
}

pub(crate) async fn compte_client_read(
    input: CompteClientInput,
    suffix: &str,
) -> Result<serde_json::Value, McpFailure> {
    validate_account_id(&input.compte_id)?;
    compte_request(
        reqwest::Method::GET,
        &format!("/v1/comptes/{}/{}", input.compte_id, suffix),
        None,
    )
    .await
}

pub(crate) async fn auditer_compte_client(
    input: AuditerCompteClientInput,
) -> Result<serde_json::Value, McpFailure> {
    validate_account_id(&input.compte_id)?;
    compte_request(
        reqwest::Method::POST,
        &format!("/v1/comptes/{}/audit", input.compte_id),
        Some(serde_json::json!({ "groupes": input.groupes })),
    )
    .await
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CompteDemanderValidationInput {
    pub compte_id: String,
    pub cible: String,
    pub empreinte: String,
    pub motif: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct CompteDemanderValidationResponse {
    pub demande_id: String,
    pub statut: String,
}

/// Creates a pending review request. It deliberately has no decision, approval or token field.
pub(crate) async fn compte_demander_validation(
    input: CompteDemanderValidationInput,
) -> Result<CompteDemanderValidationResponse, McpFailure> {
    validate_account_id(&input.compte_id)?;
    if input.cible.trim().is_empty()
        || input.empreinte.trim().is_empty()
        || input.motif.trim().is_empty()
    {
        return Err(McpFailure::invalid(
            "validation request fields must not be empty",
        ));
    }
    let path = std::env::var("RGAA_COMPTE_VALIDATIONS")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| {
            McpFailure::unsupported(
                "no validation request spool configured; set RGAA_COMPTE_VALIDATIONS",
            )
        })?;
    deposer_validation(input, &path).await
}

async fn deposer_validation(
    input: CompteDemanderValidationInput,
    path: &str,
) -> Result<CompteDemanderValidationResponse, McpFailure> {
    // The id covers target and fingerprint: two targets sharing one fingerprint
    // must not overwrite each other's pending request.
    let key = format!("{}\0{}", input.cible, input.empreinte);
    let id = format!(
        "{}-{}",
        input.compte_id,
        rgaa_remediation::deliverable_hash(key.as_bytes())
            .trim_start_matches("rgaa-deliverable-v1-")
    );
    let request = serde_json::json!({"demande_id": id, "compte_id": input.compte_id, "cible": input.cible, "empreinte": input.empreinte, "motif": input.motif, "statut": "en_attente"});
    tokio::fs::create_dir_all(path)
        .await
        .map_err(|_| McpFailure::execution("cannot create validation request spool"))?;
    tokio::fs::write(
        Path::new(path).join(format!("{id}.json")),
        serde_json::to_vec(&request)
            .map_err(|_| McpFailure::execution("cannot encode validation request"))?,
    )
    .await
    .map_err(|_| McpFailure::execution("cannot write validation request"))?;
    Ok(CompteDemanderValidationResponse {
        demande_id: id,
        statut: "en_attente".into(),
    })
}

pub(crate) async fn compte_proposer_levier(
    input: CompteProposerLevierInput,
) -> Result<CompteProposerLevierResponse, McpFailure> {
    let registre = std::env::var("RGAA_COMPTE_LEVIERS")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| {
            McpFailure::unsupported("no lever registry configured; set RGAA_COMPTE_LEVIERS")
        })?;
    deposer_proposition(input, &registre).await
}

/// Proposition de plan Auto Research (F-AR-1, décisions D7/D8/D16).
///
/// `deny_unknown_fields` refuse tout champ prix, statut ou validation fourni
/// par l'appelant (leçon B9/#613) : le prix vient de la configuration de
/// l'instance et l'approbation reste un acte humain hors bande (R10).
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CompteProposerRechercheInput {
    pub compte_id: String,
    pub description: String,
    pub marche: String,
    pub langue: String,
    #[serde(default)]
    pub concurrents: Vec<String>,
    #[serde(default)]
    pub seeds: Vec<String>,
    /// Pages à auditer, bornées pour éviter un plan démesuré.
    pub pages: u32,
    /// Requêtes à collecter, bornées de la même façon.
    pub requetes: u32,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct CompteProposerRechercheResponse {
    pub plan_id: String,
    pub etat: EtatPlan,
    pub estimation: Estimation,
    pub periode_debut: String,
    pub periode_fin: String,
    /// Toujours `false` ici : la persistance arrive avec le contrat #622.
    pub stored: bool,
    /// Pourquoi l'identifiant n'est pas encore relisible (NF-U3).
    pub raison: String,
}

pub(crate) async fn compte_proposer_recherche(
    input: CompteProposerRechercheInput,
) -> Result<CompteProposerRechercheResponse, McpFailure> {
    let cout_par_page = std::env::var("RGAA_RESEARCH_COUT_PAR_PAGE")
        .ok()
        .filter(|valeur| !valeur.trim().is_empty())
        .ok_or_else(|| {
            McpFailure::unsupported(
                "research cost per page is not configured; set RGAA_RESEARCH_COUT_PAR_PAGE from the instance configuration",
            )
        })?
        .parse::<f64>()
        .map_err(|_| McpFailure::invalid("invalid research cost per page"))?;
    proposer_recherche(input, cout_par_page)
}

fn proposer_recherche(
    input: CompteProposerRechercheInput,
    cout_par_page: f64,
) -> Result<CompteProposerRechercheResponse, McpFailure> {
    let invalide = |message: &str| McpFailure::invalid(message);
    if input.compte_id.trim().is_empty() || input.compte_id.chars().count() > 128 {
        return Err(invalide("invalid account identifier"));
    }
    if input.description.trim().is_empty() || input.description.chars().count() > 4096 {
        return Err(invalide("invalid site description"));
    }
    if input.marche.trim().is_empty() || input.langue.trim().is_empty() {
        return Err(invalide("market and language are required"));
    }
    if input.concurrents.len() > 50 || input.seeds.len() > 200 {
        return Err(invalide("too many competitors or seeds"));
    }
    if input.pages > 100_000 || input.requetes > 1_000_000 {
        return Err(invalide("research limits exceeded"));
    }
    if !cout_par_page.is_finite() || cout_par_page < 0.0 {
        return Err(invalide("invalid research cost per page"));
    }

    let periode = Periode::courante(Utc::now().date_naive());
    let plan = PlanRecherche {
        id: format!(
            "plan-{}",
            Utc::now().timestamp_nanos_opt().unwrap_or_default()
        ),
        compte: input.compte_id,
        description: input.description,
        marche: input.marche,
        langue: input.langue,
        concurrents: input.concurrents,
        seeds: input.seeds,
        etat: EtatPlan::Estimated,
    };
    let estimation = estimer(
        input.pages,
        input.requetes,
        cout_par_page,
        LIGNES_PAR_PAGE_MAX,
    )
    .map_err(|_| invalide("research cost estimate is not representable"))?;
    Ok(CompteProposerRechercheResponse {
        plan_id: plan.id,
        etat: plan.etat,
        estimation,
        periode_debut: periode.debut.to_string(),
        periode_fin: periode.fin.to_string(),
        stored: false,
        raison: "plan non persisté : contrat de stockage #622 et approbation #573 non encore disponibles"
            .into(),
    })
}

/// Writes a pending proposal next to the registry. Never writes the registry:
/// publication is the human `rgaa leviers` command.
async fn deposer_proposition(
    input: CompteProposerLevierInput,
    registre: &str,
) -> Result<CompteProposerLevierResponse, McpFailure> {
    let source = read_catalogue_file(registre, rgaa_leviers::MAX_REGISTRE_BYTES).await?;
    let operation = match input.operation {
        LevierOperation::Ajout => rgaa_leviers::Operation::Ajout,
        LevierOperation::Modification => rgaa_leviers::Operation::Modification,
        LevierOperation::Retrait => rgaa_leviers::Operation::Retrait,
    };
    let proposition = rgaa_leviers::preparer(
        &source,
        operation,
        &input.levier_id,
        input.contenu.map(|contenu| rgaa_leviers::Contenu {
            texte: contenu.texte,
            etat: contenu.etat,
            date: contenu.date,
            source: contenu.source,
        }),
        &input.source_url,
        &input.consulte_le,
        chrono::Utc::now().date_naive(),
    )
    .map_err(|error| McpFailure::invalid(error.to_string()))?;
    let octets = proposition
        .octets()
        .map_err(|error| McpFailure::invalid(error.to_string()))?;
    let id = rgaa_leviers::identifiant(&octets);
    let dossier = rgaa_leviers::dossier_propositions(Path::new(registre));
    let io = |_| McpFailure::execution("cannot write the lever proposal");
    tokio::fs::create_dir_all(&dossier).await.map_err(io)?;
    let mut entries = tokio::fs::read_dir(&dossier).await.map_err(io)?;
    let (mut deposited, mut decided) = (0usize, 0usize);
    while let Some(entry) = entries.next_entry().await.map_err(io)? {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.ends_with(".decision.json") {
            decided += 1;
        } else if name.ends_with(".json") {
            deposited += 1;
        }
    }
    if deposited.saturating_sub(decided) >= MAX_PENDING_PROPOSALS {
        return Err(McpFailure::invalid(
            "too many pending lever proposals; a human must review them first",
        ));
    }
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dossier.join(format!("{id}.json")))
        .await
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::AlreadyExists => {
                McpFailure::invalid(format!("proposal {id} was already deposited"))
            }
            _ => McpFailure::execution("cannot write the lever proposal"),
        })?;
    file.write_all(&octets).await.map_err(io)?;
    file.flush().await.map_err(io)?;
    Ok(CompteProposerLevierResponse {
        diff: proposition.diff(),
        proposition_id: id,
        statut: "proposée".into(),
    })
}

struct CataloguePaths {
    catalogue: String,
    leviers: String,
    regles: String,
}

impl CataloguePaths {
    fn from_env() -> Result<Option<Self>, McpFailure> {
        let path = |name| {
            std::env::var(name)
                .ok()
                .filter(|value| !value.trim().is_empty())
        };
        let catalogue = path("RGAA_COMPTE_CATALOGUE");
        let leviers = path("RGAA_COMPTE_LEVIERS");
        let regles = path("RGAA_COMPTE_REGLES");
        match (catalogue, leviers, regles) {
            (None, None, None) => Ok(None),
            (Some(catalogue), Some(leviers), Some(regles)) => Ok(Some(Self {
                catalogue,
                leviers,
                regles,
            })),
            _ => Err(McpFailure::invalid(format!(
                "partial opportunity configuration: present {}, missing {}",
                [
                    (
                        "RGAA_COMPTE_CATALOGUE",
                        path("RGAA_COMPTE_CATALOGUE").is_some()
                    ),
                    ("RGAA_COMPTE_LEVIERS", path("RGAA_COMPTE_LEVIERS").is_some()),
                    ("RGAA_COMPTE_REGLES", path("RGAA_COMPTE_REGLES").is_some()),
                ]
                .iter()
                .filter(|(_, present)| *present)
                .map(|(name, _)| *name)
                .collect::<Vec<_>>()
                .join(", "),
                [
                    (
                        "RGAA_COMPTE_CATALOGUE",
                        path("RGAA_COMPTE_CATALOGUE").is_none()
                    ),
                    ("RGAA_COMPTE_LEVIERS", path("RGAA_COMPTE_LEVIERS").is_none()),
                    ("RGAA_COMPTE_REGLES", path("RGAA_COMPTE_REGLES").is_none()),
                ]
                .iter()
                .filter(|(_, missing)| *missing)
                .map(|(name, _)| *name)
                .collect::<Vec<_>>()
                .join(", "),
            ))),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
struct CompteBriefAccount {
    nom: String,
    statut: String,
    mandat_present: bool,
}

#[derive(Debug, Deserialize)]
struct CompteBriefAsset {
    valeur: String,
}

#[derive(Debug, Deserialize)]
struct MemoireAgence {
    ton: String,
    secteurs: Vec<String>,
    references: Vec<String>,
}

pub(crate) async fn compte_brief(input: CompteBriefInput) -> Result<String, McpFailure> {
    let base = std::env::var("RGAA_COMPTE_BASE_URL").map_err(|_| compte_configuration_error())?;
    let key = std::env::var("RGAA_COMPTE_API_KEY").map_err(|_| compte_configuration_error())?;
    compte_brief_to(input, &base, &key).await
}

async fn compte_brief_to(
    input: CompteBriefInput,
    base: &str,
    key: &str,
) -> Result<String, McpFailure> {
    validate_account_id(&input.compte_id)?;
    let account = compte_request_to(
        base,
        key,
        reqwest::Method::GET,
        &format!("/v1/comptes/{}", input.compte_id),
        None,
    )
    .await?;
    let account: CompteBriefAccount = serde_json::from_value(account)
        .map_err(|_| McpFailure::execution("Compte API returned an invalid account"))?;
    let date = parse_brief_date(&input.date)?;
    let catalogue_paths = CataloguePaths::from_env()?;
    if !input.actifs.is_empty() || !input.opportunites.is_empty() || catalogue_paths.is_some() {
        let assets = compte_request_to(
            base,
            key,
            reqwest::Method::GET,
            &format!("/v1/comptes/{}/actifs", input.compte_id),
            None,
        )
        .await?;
        let assets: Vec<CompteBriefAsset> = serde_json::from_value(assets)
            .map_err(|_| McpFailure::execution("Compte API returned invalid account assets"))?;
        let assets: HashSet<String> = assets.into_iter().map(|asset| asset.valeur).collect();
        validate_brief_assets(&input, &assets)?;
    }
    let opportunites = match catalogue_paths.as_ref() {
        Some(paths) => Some(evaluate_brief_opportunities(&input.opportunites, date, paths).await?),
        None => None,
    };
    let memoire_value =
        compte_request_to(base, key, reqwest::Method::GET, "/v1/agence/memoire", None).await?;
    let memoire: MemoireAgence = serde_json::from_value(memoire_value)
        .map_err(|_| McpFailure::execution("Compte API returned invalid agency memory"))?;
    build_compte_brief(input, account, date, opportunites, memoire)
}

fn validate_brief_assets(
    input: &CompteBriefInput,
    assets: &HashSet<String>,
) -> Result<(), McpFailure> {
    if input
        .actifs
        .iter()
        .chain(input.opportunites.iter().map(|reference| &reference.actif))
        .any(|actif| !assets.contains(actif))
    {
        return Err(McpFailure::invalid(
            "brief references an asset not attached to this account",
        ));
    }
    Ok(())
}

fn build_compte_brief(
    input: CompteBriefInput,
    account: CompteBriefAccount,
    date: chrono::NaiveDate,
    opportunites: Option<Vec<rgaa_opportunites::Opportunite>>,
    memoire: MemoireAgence,
) -> Result<String, McpFailure> {
    let compte = rgaa_brief::Compte {
        nom: account.nom,
        prospect: account.statut == "prospect",
        mandat: account.mandat_present,
        actifs: input.actifs,
    };
    let passage = |p: BriefPassageInput| -> Result<rgaa_brief::Passage, McpFailure> {
        Ok(rgaa_brief::Passage {
            date: parse_brief_date(&p.date)?,
            constats: p
                .constats
                .into_iter()
                .map(|c| rgaa_brief::Constat {
                    actif: c.actif,
                    sujet: c.sujet,
                    description: c.description,
                    empreinte_preuve: c.empreinte_preuve,
                })
                .collect(),
        })
    };
    let courant = passage(input.passage_courant)?;
    let precedent = input.passage_precedent.map(passage).transpose()?;
    let mut markdown = rgaa_brief::assemble(
        &compte,
        &courant,
        precedent.as_ref(),
        opportunites.as_deref().unwrap_or_default(),
        date,
    )
    .to_markdown();
    if opportunites.is_none() {
        markdown.push_str("\n\nOpportunités non évaluées : aucun catalogue d’instance configuré.");
    }
    if !memoire.ton.trim().is_empty()
        || !memoire.secteurs.is_empty()
        || !memoire.references.is_empty()
    {
        markdown.push_str("\n\nMémoire de l’agence");
        if !memoire.ton.trim().is_empty() {
            markdown.push_str("\n- Ton : ");
            markdown.push_str(memoire.ton.trim());
        }
        if !memoire.secteurs.is_empty() {
            markdown.push_str("\n- Secteurs : ");
            markdown.push_str(&memoire.secteurs.join(", "));
        }
        if !memoire.references.is_empty() {
            markdown.push_str("\n- Références : ");
            markdown.push_str(&memoire.references.join(", "));
        }
    }
    Ok(markdown)
}

fn parse_brief_date(value: &str) -> Result<chrono::NaiveDate, McpFailure> {
    chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map_err(|_| McpFailure::invalid("brief dates must use YYYY-MM-DD"))
}

/// Ouvre sans suivre un lien placé sur le dernier composant du chemin.
async fn open_no_follow(path: &Path) -> std::io::Result<tokio::fs::File> {
    let mut options = tokio::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        options.custom_flags(no_follow_flag());
    }
    #[cfg(windows)]
    {
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    options.open(path).await
}

async fn read_catalogue_file(path: &str, max_bytes: usize) -> Result<String, McpFailure> {
    let path_ref = Path::new(path);
    let metadata = tokio::fs::symlink_metadata(path_ref)
        .await
        .map_err(|_| McpFailure::execution("cannot read configured opportunity catalogue files"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > max_bytes as u64
    {
        return Err(McpFailure::invalid(
            "configured opportunity files must be regular files under the size limit",
        ));
    }
    let file = open_no_follow(path_ref)
        .await
        .map_err(|_| McpFailure::execution("cannot read configured opportunity catalogue files"))?;
    let metadata = file
        .metadata()
        .await
        .map_err(|_| McpFailure::execution("cannot inspect configured opportunity files"))?;
    if !metadata.is_file() || metadata.len() > max_bytes as u64 {
        return Err(McpFailure::invalid(
            "configured opportunity files must be regular files under the size limit",
        ));
    }
    let mut contents = String::new();
    file.take(max_bytes as u64 + 1)
        .read_to_string(&mut contents)
        .await
        .map_err(|_| McpFailure::execution("cannot read configured opportunity catalogue files"))?;
    if contents.len() > max_bytes {
        return Err(McpFailure::invalid(
            "configured opportunity files must be regular files under the size limit",
        ));
    }
    Ok(contents)
}

#[cfg(unix)]
fn no_follow_flag() -> i32 {
    libc::O_NOFOLLOW
}

async fn evaluate_brief_opportunities(
    references: &[BriefOpportunityReference],
    _date: chrono::NaiveDate,
    paths: &CataloguePaths,
) -> Result<Vec<rgaa_opportunites::Opportunite>, McpFailure> {
    let catalogue_source =
        read_catalogue_file(&paths.catalogue, rgaa_catalogue::MAX_CATALOGUE_BYTES).await?;
    let leviers_source =
        read_catalogue_file(&paths.leviers, rgaa_leviers::MAX_REGISTRE_BYTES).await?;
    let regles_source =
        read_catalogue_file(&paths.regles, rgaa_opportunites::MAX_OPPORTUNITES_BYTES).await?;
    let catalogue = rgaa_catalogue::depuis_toml(&catalogue_source)
        .map_err(|_| McpFailure::execution("configured opportunity catalogue is invalid"))?;
    rgaa_catalogue::validate(&catalogue)
        .map_err(|_| McpFailure::execution("configured opportunity catalogue is invalid"))?;
    let leviers = rgaa_leviers::charger(&leviers_source)
        .map_err(|_| McpFailure::execution("configured opportunity levers are invalid"))?;
    let regles = rgaa_opportunites::depuis_toml(&regles_source)
        .map_err(|_| McpFailure::execution("configured opportunity rules are invalid"))?;
    rgaa_opportunites::validate(&regles, &catalogue)
        .map_err(|_| McpFailure::execution("configured opportunity rules are invalid"))?;

    let now = chrono::Utc::now().date_naive();
    let leviers_a_valider = rgaa_leviers::Registre {
        schema_version: leviers.schema_version,
        leviers: leviers
            .leviers
            .iter()
            .filter(|levier| {
                !levier
                    .date_revue_humaine
                    .as_deref()
                    .and_then(|date| chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok())
                    .is_some_and(|date| date > now)
            })
            .cloned()
            .collect(),
    };
    rgaa_leviers::validate(&leviers_a_valider)
        .map_err(|_| McpFailure::execution("configured opportunity levers are invalid"))?;
    let known_levers: HashSet<_> = leviers
        .leviers
        .iter()
        .map(|lever| lever.id.as_str())
        .collect();
    if regles
        .regles
        .iter()
        .any(|rule| !known_levers.contains(rule.levier_id.as_str()))
    {
        return Err(McpFailure::execution(
            "configured opportunity rules reference a missing lever",
        ));
    }

    let mut result = Vec::new();
    for reference in references {
        if !regles
            .regles
            .iter()
            .any(|regle| regle.id == reference.regle_id)
        {
            return Err(McpFailure::invalid("unknown opportunity rule reference"));
        }
    }
    for regle in &regles.regles {
        for reference in references
            .iter()
            .filter(|reference| reference.regle_id == regle.id)
        {
            let mut constats = Vec::new();
            for preuve in &reference.preuves {
                for controle in &regle.controles_rgaa {
                    constats.push(rgaa_opportunites::Constat {
                        controle_rgaa: Some(controle.clone()),
                        mecanisme: None,
                        actif: reference.actif.clone(),
                        origine: regle.origine,
                        empreinte_preuve: preuve.clone(),
                        impact_relecteur: None,
                        proposition_impact_machine: None,
                    });
                }
                for mecanisme in &regle.mecanismes {
                    constats.push(rgaa_opportunites::Constat {
                        controle_rgaa: None,
                        mecanisme: Some(mecanisme.clone()),
                        actif: reference.actif.clone(),
                        origine: regle.origine,
                        empreinte_preuve: preuve.clone(),
                        impact_relecteur: None,
                        proposition_impact_machine: None,
                    });
                }
            }
            let mut evaluation =
                rgaa_opportunites::evaluate(&regles, &catalogue, &leviers, &constats, now);
            evaluation.retain(|opportunite| {
                opportunite.regle_id == reference.regle_id && opportunite.actif == reference.actif
            });
            result.extend(evaluation);
        }
    }
    Ok(result)
}

pub(crate) async fn compte_request(
    method: reqwest::Method,
    path: &str,
    body: Option<serde_json::Value>,
) -> Result<serde_json::Value, McpFailure> {
    let base = std::env::var("RGAA_COMPTE_BASE_URL").map_err(|_| compte_configuration_error())?;
    let key = std::env::var("RGAA_COMPTE_API_KEY").map_err(|_| compte_configuration_error())?;
    compte_request_to(&base, &key, method, path, body).await
}

async fn compte_request_to(
    base: &str,
    key: &str,
    method: reqwest::Method,
    path: &str,
    body: Option<serde_json::Value>,
) -> Result<serde_json::Value, McpFailure> {
    if key.trim().is_empty() {
        return Err(compte_configuration_error());
    }
    let mut base = parse_compte_base_url(base)?;
    let (path, query) = path
        .split_once('?')
        .map_or((path, None), |(path, query)| (path, Some(query)));
    base.set_path(&format!("{}{}", base.path().trim_end_matches('/'), path));
    base.set_query(query);
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| McpFailure::execution("Compte HTTP client unavailable"))?;
    let mut request = client.request(method, base).bearer_auth(key);
    if let Some(body) = body {
        request = request.json(&body);
    }
    let response = request
        .send()
        .await
        .map_err(|_| McpFailure::execution("Compte API request failed"))?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(McpFailure::execution(if path.ends_with("/actifs") {
            "Compte API assets route is unavailable"
        } else {
            "Compte inconnu"
        }));
    }
    if !response.status().is_success() {
        return Err(McpFailure::execution("Compte API rejected the request"));
    }
    let mut value: serde_json::Value = response
        .json()
        .await
        .map_err(|_| McpFailure::execution("Compte API returned an invalid response"))?;
    redact_secret(&mut value, key);
    Ok(value)
}

fn redact_secret(value: &mut serde_json::Value, secret: &str) {
    match value {
        serde_json::Value::String(text) => *text = text.replace(secret, "[REDACTED]"),
        serde_json::Value::Array(items) => items
            .iter_mut()
            .for_each(|item| redact_secret(item, secret)),
        serde_json::Value::Object(items) => {
            let entries = std::mem::take(items);
            for (key, mut item) in entries {
                redact_secret(&mut item, secret);
                items.insert(key.replace(secret, "[REDACTED]"), item);
            }
        }
        _ => {}
    }
}

fn parse_compte_base_url(value: &str) -> Result<reqwest::Url, McpFailure> {
    let base = reqwest::Url::parse(value).map_err(|_| compte_configuration_error())?;
    if !matches!(base.scheme(), "http" | "https")
        || base.host_str().is_none()
        || !base.username().is_empty()
        || base.password().is_some()
        || base.query().is_some()
        || base.fragment().is_some()
    {
        return Err(compte_configuration_error());
    }
    Ok(base)
}

pub(crate) fn validate_compte_import(input: &CompteImportInput) -> Result<(), McpFailure> {
    if input.urls.is_some() == input.csv.is_some() {
        return Err(McpFailure::invalid("provide exactly one of urls or csv"));
    }
    if let Some(csv) = &input.csv {
        if csv.len() > MAX_IMPORT_BYTES {
            return Err(McpFailure::invalid("import exceeds server limits"));
        }
        let mut reader = csv::ReaderBuilder::new().from_reader(csv.as_bytes());
        if !reader
            .headers()
            .is_ok_and(|header| header.len() == 1 && header.get(0) == Some("url"))
        {
            return Err(McpFailure::invalid("CSV must have a url header"));
        }
        let mut count = 0;
        for row in reader.records() {
            let row = row.map_err(|_| McpFailure::invalid("invalid account CSV"))?;
            if row.len() != 1 {
                return Err(McpFailure::invalid("CSV must contain one URL column"));
            }
            if !row[0].trim().is_empty() {
                count += 1;
                if count > MAX_IMPORT_ROWS {
                    return Err(McpFailure::invalid("import exceeds server limits"));
                }
                validate_account_url(row[0].trim())?;
            }
        }
    }
    if let Some(urls) = &input.urls {
        if urls.is_empty() || urls.len() > MAX_IMPORT_ROWS {
            return Err(McpFailure::invalid("import exceeds server limits"));
        }
        for url in urls {
            validate_account_url(url)?;
        }
    }
    Ok(())
}

pub(crate) fn validate_account_url(value: &str) -> Result<(), McpFailure> {
    let url = reqwest::Url::parse(value).map_err(|_| McpFailure::invalid("invalid account URL"))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() || value.len() > 2048 {
        return Err(McpFailure::invalid(
            "account URL must use http or https and be at most 2048 characters",
        ));
    }
    Ok(())
}

pub(crate) fn validate_account_id(value: &str) -> Result<(), McpFailure> {
    if value.len() != 36
        || !value.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
    {
        return Err(McpFailure::invalid("invalid account identifier"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recherche_input() -> CompteProposerRechercheInput {
        serde_json::from_value(serde_json::json!({
            "compte_id": "compte-1",
            "description": "Boutique de livres audio",
            "marche": "FR",
            "langue": "fr",
            "concurrents": ["https://concurrent.example/"],
            "seeds": ["livre audio"],
            "pages": 10,
            "requetes": 60000,
        }))
        .unwrap()
    }

    #[test]
    fn proposition_recherche_refuse_prix_statut_et_validation() {
        for champ in ["prix", "cout_par_page", "statut", "validation", "approuve"] {
            let mut valeur = serde_json::to_value(recherche_input()).unwrap();
            valeur
                .as_object_mut()
                .unwrap()
                .insert(champ.into(), serde_json::json!(1));
            assert!(
                serde_json::from_value::<CompteProposerRechercheInput>(valeur).is_err(),
                "{champ} doit être refusé"
            );
        }
    }

    #[test]
    fn proposition_recherche_est_estimee_non_persistee_et_sans_approbation() {
        let reponse = proposer_recherche(recherche_input(), 0.13).unwrap();
        assert!(reponse.plan_id.starts_with("plan-"));
        assert_eq!(reponse.etat, EtatPlan::Estimated);
        assert_eq!(reponse.estimation.cout_estime, 1.3);
        assert_eq!(reponse.estimation.appels_gsc, 3);
        assert!(!reponse.stored);
        assert!(reponse.raison.contains("#622"));
        let fin = chrono::NaiveDate::parse_from_str(&reponse.periode_fin, "%Y-%m-%d").unwrap();
        assert_eq!(fin, Utc::now().date_naive() - chrono::Duration::days(3));
        assert!(reponse.etat.avancer(EtatPlan::Approved).is_err());
        assert!(proposer_recherche(recherche_input(), -1.0).is_err());
    }

    // Comparer les valeurs ne suffit pas : 0x20000 est juste sur x86_64 (la CI) et faux
    // sur aarch64. On vérifie la source, sans les blancs pour ignorer la mise en forme ;
    // concat! évite que le motif se trouve lui-même.
    #[cfg(unix)]
    #[test]
    fn no_follow_flag_comes_from_libc() {
        let source: String = include_str!("compte.rs").split_whitespace().collect();
        assert!(source.contains(concat!("fnno_follow_flag()->i32{libc::", "O_NOFOLLOW}")));
    }

    fn proposition(source_url: &str) -> CompteProposerLevierInput {
        serde_json::from_value(serde_json::json!({
            "operation": "ajout",
            "levier_id": "levier-test",
            "contenu": {
                "texte": "Levier-test fictif",
                "etat": "levier-test",
                "date": "2026-01-01",
                "source": "https://example.invalid/texte"
            },
            "source_url": source_url,
            "consulte_le": "2026-01-02"
        }))
        .unwrap()
    }

    #[tokio::test]
    async fn validation_requests_for_distinct_targets_do_not_overwrite_each_other() {
        let directory = tempfile::tempdir().unwrap();
        let chemin = directory.path().to_str().unwrap();
        let demande = |cible: &str| CompteDemanderValidationInput {
            compte_id: "00000000-0000-0000-0000-000000000001".into(),
            cible: cible.into(),
            empreinte: "sha256:aa".into(),
            motif: format!("motif {cible}"),
        };
        let a = deposer_validation(demande("critere:1.1"), chemin)
            .await
            .unwrap();
        let b = deposer_validation(demande("livrable:rapport"), chemin)
            .await
            .unwrap();
        assert_ne!(a.demande_id, b.demande_id);
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 2);
        assert_eq!(a.statut, "en_attente");
    }

    #[tokio::test]
    async fn a_deposit_never_touches_the_published_registry() {
        let directory = tempfile::tempdir().unwrap();
        let registre = directory.path().join("leviers.toml");
        let publie = "schema_version = 1\nleviers = []\n";
        std::fs::write(&registre, publie).unwrap();
        let chemin = registre.to_str().unwrap();
        let dossier = rgaa_leviers::dossier_propositions(&registre);

        assert!(deposer_proposition(proposition(""), chemin).await.is_err());
        assert!(!dossier.exists());

        let url = "https://example.invalid/veille";
        let depot = deposer_proposition(proposition(url), chemin).await.unwrap();
        assert_eq!(depot.statut, "proposée");
        assert!(depot.diff.contains("+ texte = \"Levier-test fictif\""));
        assert!(dossier
            .join(format!("{}.json", depot.proposition_id))
            .is_file());
        assert_eq!(std::fs::read_to_string(&registre).unwrap(), publie);
        assert!(deposer_proposition(proposition(url), chemin).await.is_err());

        // The caller cannot date its own review.
        assert!(serde_json::from_str::<LevierContenuInput>(
            r#"{"texte":"t","etat":"e","date":"2026-01-01","source":"s","date_revue_humaine":"2026-01-02"}"#
        )
        .is_err());
    }

    #[test]
    fn compte_tools_reject_unknown_fields_and_unsafe_instance_schemes() {
        assert!(
            serde_json::from_str::<CompteCreateInput>(r#"{"nom":"Agence","extra":true}"#).is_err()
        );
        let input = CompteImportInput {
            urls: Some(vec!["file:///etc/passwd".into()]),
            csv: None,
        };
        assert!(validate_compte_import(&input).is_err());
        assert!(parse_compte_base_url("file:///tmp/api").is_err());
        let mut response = serde_json::json!({"message":"bearer-secret"});
        redact_secret(&mut response, "bearer-secret");
        assert_eq!(response["message"], "[REDACTED]");
    }

    #[tokio::test]
    async fn missing_account_configuration_is_not_reported_as_invalid_input() {
        for key in ["", "   "] {
            let error = compte_request_to(
                "http://127.0.0.1:1",
                key,
                reqwest::Method::GET,
                "/v1/comptes?limit=5&offset=0",
                None,
            )
            .await
            .expect_err("missing API key is a configuration error");

            let error = error.into_error_data();
            assert_eq!(
                error.data.as_ref().unwrap()["code"],
                "UNSUPPORTED_CONFIGURATION"
            );
            assert!(error.message.contains("RGAA_COMPTE_BASE_URL"));
            assert!(error.message.contains("RGAA_COMPTE_API_KEY"));
            assert!(error.message.contains("compte instance"));
        }
    }

    #[test]
    fn invalid_account_base_urls_are_configuration_errors() {
        for base in ["", "not a url", "file:///tmp/api"] {
            let error = parse_compte_base_url(base).expect_err("invalid configuration");
            let error = error.into_error_data();
            assert_eq!(
                error.data.as_ref().unwrap()["code"],
                "UNSUPPORTED_CONFIGURATION"
            );
            assert!(error.message.contains("RGAA_COMPTE_BASE_URL"));
            assert!(error.message.contains("RGAA_COMPTE_API_KEY"));
            assert!(error.message.contains("compte instance"));
        }
    }

    #[test]
    fn brief_is_stable_for_identical_structured_input() {
        let input: CompteBriefInput = serde_json::from_str(
            r#"{
            "compte_id":"00000000-0000-0000-0000-000000000001","actifs":[],
            "passage_courant":{"date":"2026-12-01","constats":[]},
            "passage_precedent":null,"opportunites":[],"date":"2026-12-04"
        }"#,
        )
        .expect("valid brief input");
        let account = CompteBriefAccount {
            nom: "Agence".into(),
            statut: "prospect".into(),
            mandat_present: false,
        };
        let date = parse_brief_date("2026-12-04").expect("fixture date");
        let markdown = build_compte_brief(
            input.clone(),
            account.clone(),
            date,
            None,
            MemoireAgence {
                ton: String::new(),
                secteurs: vec![],
                references: vec![],
            },
        )
        .expect("brief");
        assert!(markdown.contains("aucun catalogue d’instance configuré"));
        assert_eq!(
            markdown,
            build_compte_brief(
                input,
                account,
                date,
                None,
                MemoireAgence {
                    ton: String::new(),
                    secteurs: vec![],
                    references: vec![]
                }
            )
            .expect("brief")
        );
    }

    #[test]
    fn brief_input_rejects_caller_supplied_mandate() {
        let input = r#"{"compte_id":"00000000-0000-0000-0000-000000000001","mandat":true,"actifs":[],"passage_courant":{"date":"2026-12-01","constats":[]},"passage_precedent":null,"opportunites":[],"date":"2026-12-04"}"#;
        assert!(serde_json::from_str::<CompteBriefInput>(input).is_err());
    }

    #[test]
    fn brief_rejects_caller_supplied_offer_price_and_validation() {
        let mut input = serde_json::json!({
            "compte_id":"00000000-0000-0000-0000-000000000001",
            "actifs":[],
            "passage_courant":{"date":"2026-12-01","constats":[]},
            "passage_precedent":null,
            "opportunites":[{"regle_id":"regle-fixture","actif":"actif-fixture","preuves":[]}],
            "date":"2026-12-04"
        });
        for (field, value) in [
            (
                "prix",
                serde_json::json!({"minimum":0,"maximum":0,"devise":"fixture"}),
            ),
            ("offre", serde_json::json!({"id":"offre-fixture"})),
            ("validation", serde_json::json!({"relecteur":"fixture"})),
        ] {
            input["opportunites"][0][field] = value;
            assert!(serde_json::from_value::<CompteBriefInput>(input.clone()).is_err());
            input["opportunites"][0]
                .as_object_mut()
                .expect("reference object")
                .remove(field);
        }
    }

    #[test]
    fn brief_rejects_assets_not_owned_by_account() {
        let input: CompteBriefInput = serde_json::from_value(serde_json::json!({
            "compte_id":"00000000-0000-0000-0000-000000000001",
            "actifs":["actif-autre"], "passage_courant":{"date":"2026-12-01","constats":[]},
            "passage_precedent":null, "opportunites":[], "date":"2026-12-04"
        }))
        .expect("brief input fixture");
        assert!(
            validate_brief_assets(&input, &HashSet::from(["actif-compte".to_owned()])).is_err()
        );
        let input: CompteBriefInput = serde_json::from_value(serde_json::json!({
            "compte_id":"00000000-0000-0000-0000-000000000001", "actifs":[],
            "passage_courant":{"date":"2026-12-01","constats":[]}, "passage_precedent":null,
            "opportunites":[{"regle_id":"regle-fixture","actif":"actif-autre","preuves":[]}], "date":"2026-12-04"
        })).expect("brief reference fixture");
        assert!(
            validate_brief_assets(&input, &HashSet::from(["actif-compte".to_owned()])).is_err()
        );
    }

    #[tokio::test]
    async fn brief_opportunities_come_from_validated_instance_data_and_reviewed_levers() {
        use std::fs;

        let directory =
            std::env::temp_dir().join(format!("rgaa-compte-brief-fixture-{}", std::process::id()));
        fs::create_dir_all(&directory).expect("fixture directory");
        let catalogue_path = directory.join("catalogue.toml");
        let leviers_path = directory.join("leviers.toml");
        let regles_path = directory.join("regles.toml");
        let catalogue = r#"[[offres]]
id = "offre-fixture"
intitule = "Offre factice"
description = "Fixture factice, sans contenu commercial"
unite = "unite-fixture"

[offres.validation]
relecteur = "relecteur-fixture"
date = "2026-12-01T00:00:00Z"

[offres.prix]
minimum = 0
maximum = 0
devise = "fixture"

[offres.prix.validation]
relecteur = "relecteur-fixture"
date = "2026-12-01T00:00:00Z"
"#;
        let levier = |review: &str| {
            format!(
                "schema_version = 1\n[[leviers]]\nid = \"levier-fixture\"\ntexte = \"Levier factice\"\netat = \"fixture\"\ndate = \"2026-12-01\"\nsource = \"fixture://levier\"\ndate_revue_humaine = {review}\n"
            )
        };
        let regles = r#"schema_version = 1
[[regles]]
id = "regle-fixture"
controles_rgaa = ["1.1"]
offre_id = "offre-fixture"
levier_id = "levier-fixture"
origine = "verdict_automatique"
"#;
        fs::write(&catalogue_path, catalogue).expect("catalogue fixture");
        fs::write(&leviers_path, levier("\"2026-12-01\"")).expect("reviewed lever fixture");
        fs::write(&regles_path, regles).expect("rules fixture");
        let paths = CataloguePaths {
            catalogue: catalogue_path.display().to_string(),
            leviers: leviers_path.display().to_string(),
            regles: regles_path.display().to_string(),
        };
        let reference = BriefOpportunityReference {
            regle_id: "regle-fixture".into(),
            actif: "actif-fixture".into(),
            preuves: vec!["sha256:fixture".into()],
        };
        let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 4).expect("fixture date");
        let opportunities =
            evaluate_brief_opportunities(std::slice::from_ref(&reference), date, &paths)
                .await
                .expect("fixture opportunities");
        assert_eq!(opportunities.len(), 1);
        assert_eq!(opportunities[0].prix.as_ref().map(|p| p.minimum), Some(0));
        let input = serde_json::from_value::<CompteBriefInput>(serde_json::json!({
            "compte_id":"00000000-0000-0000-0000-000000000001",
            "actifs":[],
            "passage_courant":{"date":"2026-12-01","constats":[]},
            "passage_precedent":null,
            "opportunites":[{"regle_id":"regle-fixture","actif":"actif-fixture","preuves":["sha256:fixture"]}],
            "date":"2026-12-04"
        }))
        .expect("brief input fixture");
        let markdown = build_compte_brief(
            input,
            CompteBriefAccount {
                nom: "Compte fixture".into(),
                statut: "prospect".into(),
                mandat_present: false,
            },
            date,
            Some(opportunities),
            MemoireAgence {
                ton: String::new(),
                secteurs: vec![],
                references: vec![],
            },
        )
        .expect("brief with catalogue opportunity");
        assert!(markdown.contains("Offre factice"));
        assert!(markdown.contains("prix catalogue : 0–0 fixture"));
        assert!(markdown.contains("preuves fournies par l’appelant, non vérifiées par le moteur"));
        let unknown = BriefOpportunityReference {
            regle_id: "regle-inconnue-fixture".into(),
            actif: "actif-fixture".into(),
            preuves: vec!["sha256:fixture".into()],
        };
        assert!(evaluate_brief_opportunities(&[unknown], date, &paths)
            .await
            .is_err());
        let shared_trigger_rules = format!("{regles}\n[[regles]]\nid = \"regle-partage-fixture\"\ncontroles_rgaa = [\"1.1\"]\noffre_id = \"offre-fixture\"\nlevier_id = \"levier-fixture\"\norigine = \"verdict_automatique\"\n");
        fs::write(&regles_path, shared_trigger_rules).expect("shared trigger rules fixture");
        let scoped = evaluate_brief_opportunities(
            &[
                BriefOpportunityReference {
                    regle_id: "regle-partage-fixture".into(),
                    actif: "actif-fixture".into(),
                    preuves: vec!["sha256:second-fixture".into()],
                },
                BriefOpportunityReference {
                    regle_id: "regle-fixture".into(),
                    actif: "actif-fixture".into(),
                    preuves: vec!["sha256:first-fixture".into()],
                },
            ],
            date,
            &paths,
        )
        .await
        .expect("scoped evaluations");
        assert_eq!(scoped.len(), 2);
        assert_eq!(scoped[0].regle_id, "regle-fixture");
        assert_eq!(scoped[0].preuves, ["sha256:first-fixture"]);
        assert_eq!(scoped[1].regle_id, "regle-partage-fixture");
        assert_eq!(scoped[1].preuves, ["sha256:second-fixture"]);
        fs::write(&regles_path, regles).expect("restore rules fixture");
        fs::write(
            &regles_path,
            regles.replace(
                "controles_rgaa = [\"1.1\"]",
                "controles_rgaa = [\"1.1\", \"2.1\"]",
            ),
        )
        .expect("all-trigger rules fixture");
        assert_eq!(
            evaluate_brief_opportunities(std::slice::from_ref(&reference), date, &paths)
                .await
                .expect("all triggers evaluated")
                .len(),
            1
        );
        fs::write(&regles_path, regles).expect("restore rules fixture");
        fs::write(
            &catalogue_path,
            catalogue.replace("minimum = 0\nmaximum = 0", "minimum = 1\nmaximum = 0"),
        )
        .expect("invalid catalogue fixture");
        assert!(
            evaluate_brief_opportunities(std::slice::from_ref(&reference), date, &paths)
                .await
                .is_err()
        );
        fs::write(&catalogue_path, catalogue).expect("restore catalogue fixture");
        fs::write(
            &regles_path,
            regles.replace("levier-fixture", "levier-absent-fixture"),
        )
        .expect("missing lever fixture");
        assert!(
            evaluate_brief_opportunities(std::slice::from_ref(&reference), date, &paths)
                .await
                .is_err()
        );
        fs::write(&regles_path, regles).expect("restore rules fixture");
        let no_offer_validation = catalogue
            .replace(
                "[offres.validation]\nrelecteur = \"relecteur-fixture\"\ndate = \"2026-12-01T00:00:00Z\"\n\n",
                "",
            )
            .replace(
                "[offres.prix]\nminimum = 0\nmaximum = 0\ndevise = \"fixture\"\n\n[offres.prix.validation]\nrelecteur = \"relecteur-fixture\"\ndate = \"2026-12-01T00:00:00Z\"\n",
                "",
            );
        fs::write(&catalogue_path, &no_offer_validation).expect("unvalidated offer fixture");
        assert!(evaluate_brief_opportunities(
            &[BriefOpportunityReference {
                regle_id: "regle-fixture".into(),
                actif: "actif-fixture".into(),
                preuves: vec!["sha256:fixture".into()],
            }],
            date,
            &paths,
        )
        .await
        .expect("unvalidated offer without price is excluded")
        .is_empty());
        fs::write(&catalogue_path, catalogue).expect("restore catalogue fixture");
        let unreviewed_lever = format!("{}\n[[leviers]]\nid = \"levier-non-relu-fixture\"\ntexte = \"Levier factice non relu\"\netat = \"fixture\"\ndate = \"2026-12-01\"\nsource = \"fixture://levier-non-relu\"\n", levier("\"2026-12-01\""));
        let extra_rule = format!("{regles}\n[[regles]]\nid = \"regle-levier-non-relu-fixture\"\ncontroles_rgaa = [\"1.1\"]\noffre_id = \"offre-fixture\"\nlevier_id = \"levier-non-relu-fixture\"\norigine = \"verdict_automatique\"\n");
        fs::write(&leviers_path, unreviewed_lever).expect("unreviewed lever fixture");
        fs::write(&regles_path, extra_rule).expect("unreviewed lever rule fixture");
        assert_eq!(
            evaluate_brief_opportunities(std::slice::from_ref(&reference), date, &paths)
                .await
                .expect("unreviewed lever excludes only its rule")
                .len(),
            1
        );
        fs::write(&regles_path, regles).expect("restore rules fixture");
        let future_review = format!(
            "{}\n[[leviers]]\nid = \"levier-revue-future-fixture\"\ntexte = \"Levier factice\"\netat = \"fixture\"\ndate = \"2026-12-01\"\nsource = \"fixture://levier-futur\"\ndate_revue_humaine = \"2099-12-01\"\n",
            levier("\"2026-12-01\"")
        );
        fs::write(&leviers_path, future_review).expect("future review fixture");
        assert_eq!(
            evaluate_brief_opportunities(&[reference], date, &paths)
                .await
                .expect("future review excludes only its lever")
                .len(),
            1
        );
        fs::remove_dir_all(directory).expect("remove fixture directory");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn configured_catalogue_files_are_bounded_regular_non_symlinks() {
        use std::os::unix::fs::symlink;

        let directory = std::env::temp_dir().join(format!(
            "rgaa-compte-brief-file-fixture-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).expect("fixture directory");
        let regular = directory.join("regular.toml");
        let link = directory.join("link.toml");
        std::fs::write(&regular, "fixture").expect("regular fixture file");
        symlink(&regular, &link).expect("symlink fixture");
        assert_eq!(
            read_catalogue_file(regular.to_str().expect("path"), 7)
                .await
                .unwrap(),
            "fixture"
        );
        assert!(read_catalogue_file(link.to_str().expect("path"), 7)
            .await
            .is_err());
        assert!(read_catalogue_file(regular.to_str().expect("path"), 6)
            .await
            .is_err());
        assert!(read_catalogue_file(directory.to_str().expect("path"), 7)
            .await
            .is_err());
        std::fs::remove_dir_all(directory).expect("remove fixture directory");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn configured_catalogue_files_do_not_follow_reparse_points() {
        use std::os::windows::fs::symlink_file;

        let directory = tempfile::tempdir().expect("fixture directory");
        let regular = directory.path().join("regular.toml");
        let link = directory.path().join("link.toml");
        let fixture = "fixture";
        let max_bytes = fixture.len();
        std::fs::write(&regular, fixture).expect("regular fixture file");
        symlink_file(&regular, &link).expect("symlink fixture");
        assert!(
            read_catalogue_file(regular.to_str().expect("path"), max_bytes)
                .await
                .is_ok()
        );
        assert!(read_catalogue_file(link.to_str().expect("path"), max_bytes)
            .await
            .is_err());
    }

    // `read_catalogue_file` refuse un lien avant de l'ouvrir : seule l'ouverture
    // directe prouve le drapeau qui couvre un remplacement entre les deux.
    #[cfg(windows)]
    #[tokio::test]
    async fn configured_catalogue_files_do_not_follow_reparse_points_at_open() {
        use std::os::windows::fs::symlink_file;

        let directory =
            std::env::temp_dir().join(format!("rgaa-compte-open-fixture-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("fixture directory");
        let regular = directory.join("regular.toml");
        let link = directory.join("link.toml");
        std::fs::write(&regular, "fixture").expect("regular fixture file");
        symlink_file(&regular, &link).expect("symlink fixture");
        let file = open_no_follow(&link).await.expect("open the link itself");
        assert!(!file.metadata().await.expect("handle metadata").is_file());
        drop(file);
        std::fs::remove_dir_all(directory).expect("remove fixture directory");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn configured_catalogue_files_do_not_follow_symlinks_at_open() {
        use std::os::unix::fs::symlink;

        let directory =
            std::env::temp_dir().join(format!("rgaa-compte-open-fixture-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("fixture directory");
        let regular = directory.join("regular.toml");
        let link = directory.join("link.toml");
        std::fs::write(&regular, "fixture").expect("regular fixture file");
        symlink(&regular, &link).expect("symlink fixture");
        assert!(open_no_follow(&regular).await.is_ok());
        let error = open_no_follow(&link)
            .await
            .expect_err("opening a symlink must fail without following it");
        assert_eq!(error.raw_os_error(), Some(libc::ELOOP));
        std::fs::remove_dir_all(directory).expect("remove fixture directory");
    }

    #[tokio::test]
    async fn brief_uses_instance_account_and_handles_missing_key_and_unknown_account() {
        use std::io::{Read, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("local listener");
        let address = listener.local_addr().expect("listener address");
        let server = std::thread::spawn(move || {
            for (path, status, body) in [
                (
                    "/v1/comptes/00000000-0000-0000-0000-000000000001",
                    "200 OK",
                    r#"{"nom":"Prospect API","statut":"prospect","mandat_present":true}"#,
                ),
                (
                    "/v1/agence/memoire",
                    "200 OK",
                    r#"{"ton":"direct","secteurs":[],"references":[]}"#,
                ),
                (
                    "/v1/comptes/00000000-0000-0000-0000-000000000001",
                    "200 OK",
                    r#"{"nom":"Prospect API","statut":"prospect","mandat_present":false}"#,
                ),
                (
                    "/v1/agence/memoire",
                    "200 OK",
                    r#"{"ton":"direct","secteurs":[],"references":[]}"#,
                ),
                (
                    "/v1/comptes/00000000-0000-0000-0000-000000000001",
                    "404 Not Found",
                    r#"{"message":"secret-key"}"#,
                ),
            ] {
                let (mut stream, _) = listener.accept().expect("local client connection");
                let mut request = Vec::new();
                let mut buffer = [0; 4096];
                loop {
                    let count = stream.read(&mut buffer).expect("request bytes");
                    request.extend_from_slice(&buffer[..count]);
                    if String::from_utf8_lossy(&request).contains("\r\n\r\n") {
                        break;
                    }
                }
                let request = String::from_utf8_lossy(&request);
                assert!(request.starts_with(&format!("GET {path}")), "{request}");
                assert!(request
                    .to_ascii_lowercase()
                    .contains("authorization: bearer secret-key"));
                write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).expect("local response");
            }
        });
        let base = format!("http://{address}");
        let input = || {
            serde_json::from_str::<CompteBriefInput>(
                r#"{"compte_id":"00000000-0000-0000-0000-000000000001","actifs":[],"passage_courant":{"date":"2026-12-01","constats":[]},"passage_precedent":null,"opportunites":[],"date":"2026-12-04"}"#,
            )
            .expect("valid brief input")
        };
        let avec_mandat = compte_brief_to(input(), &base, "secret-key")
            .await
            .expect("brief with mandate");
        assert!(avec_mandat.contains("Prospect API"));
        assert!(!avec_mandat.contains("Prérequis avant toute action active"));
        let sans_mandat = compte_brief_to(input(), &base, "secret-key")
            .await
            .expect("brief without mandate");
        assert!(sans_mandat.contains("Prérequis avant toute action active"));
        let unknown = compte_brief_to(input(), &base, "secret-key")
            .await
            .expect_err("unknown account");
        assert!(format!("{unknown:?}").contains("Compte inconnu"));
        assert!(!format!("{unknown:?}").contains("secret-key"));
        let no_key = compte_request_to(
            &base,
            "",
            reqwest::Method::GET,
            "/v1/comptes/00000000-0000-0000-0000-000000000001",
            None,
        )
        .await
        .expect_err("missing API key");
        assert!(!format!("{no_key:?}").contains("secret-key"));
        server.join().expect("fake API server");
    }

    #[tokio::test]
    async fn missing_assets_route_has_an_explicit_error() {
        use std::io::{Read, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("local listener");
        let address = listener.local_addr().expect("listener address");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("local client connection");
            let mut request = Vec::new();
            let mut buffer = [0; 1024];
            loop {
                let count = stream.read(&mut buffer).expect("request bytes");
                request.extend_from_slice(&buffer[..count]);
                if String::from_utf8_lossy(&request).contains("\r\n\r\n") {
                    break;
                }
            }
            let body = r#"{"message":"not found"}"#;
            write!(
                stream,
                "HTTP/1.1 404 Not Found\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .expect("local response");
        });
        let error = compte_request_to(
            &format!("http://{address}"),
            "secret-key",
            reqwest::Method::GET,
            "/v1/comptes/00000000-0000-0000-0000-000000000001/actifs",
            None,
        )
        .await
        .expect_err("missing assets route");
        let message = error.into_error_data().message;
        assert!(message.contains("assets route is unavailable"), "{message}");
        assert!(!message.contains("Compte inconnu"));
        server.join().expect("fake API server");
    }

    #[tokio::test]
    async fn account_http_client_uses_only_the_local_api_and_redacts_reflected_key() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("local listener");
        let address = listener.local_addr().expect("listener address");
        let server = std::thread::spawn(move || {
            let expected = [
                "GET /v1/comptes?limit=10&offset=0",
                "GET /v1/comptes/00000000-0000-0000-0000-000000000001",
                "POST /v1/comptes",
                "POST /v1/comptes/00000000-0000-0000-0000-000000000001/actifs",
                "POST /v1/comptes/import",
            ];
            for (index, route) in expected.into_iter().enumerate() {
                let (mut stream, _) = listener.accept().expect("local client connection");
                let mut request = Vec::new();
                let mut buffer = [0; 4096];
                loop {
                    let count = stream.read(&mut buffer).expect("request bytes");
                    if count == 0 {
                        break;
                    }
                    request.extend_from_slice(&buffer[..count]);
                    let text = String::from_utf8_lossy(&request);
                    if text.contains("\r\n\r\n") {
                        let (headers, body) = text.split_once("\r\n\r\n").expect("HTTP headers");
                        let length = headers
                            .lines()
                            .find_map(|line| {
                                line.to_ascii_lowercase()
                                    .strip_prefix("content-length: ")
                                    .and_then(|value| value.parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if body.len() >= length {
                            break;
                        }
                    }
                }
                let request = String::from_utf8_lossy(&request);
                assert!(
                    request.starts_with(route),
                    "unexpected local API route: {request}"
                );
                assert!(request
                    .to_ascii_lowercase()
                    .contains("authorization: bearer secret-key"));
                let body = r#"{"secret-key":"secret-key"}"#;
                let status = if index == 4 {
                    "500 Internal Server Error"
                } else {
                    "200 OK"
                };
                write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).expect("local response");
            }
        });
        let base = format!("http://{address}");
        let paths = [
            (reqwest::Method::GET, "/v1/comptes?limit=10&offset=0", None),
            (
                reqwest::Method::GET,
                "/v1/comptes/00000000-0000-0000-0000-000000000001",
                None,
            ),
            (
                reqwest::Method::POST,
                "/v1/comptes",
                Some(serde_json::json!({"nom":"Agence","statut":"prospect"})),
            ),
            (
                reqwest::Method::POST,
                "/v1/comptes/00000000-0000-0000-0000-000000000001/actifs",
                Some(serde_json::json!({"type_actif":"url","valeur":"https://example.test"})),
            ),
            (
                reqwest::Method::POST,
                "/v1/comptes/import",
                Some(serde_json::json!({"urls":["https://example.test"]})),
            ),
        ];
        for (index, (method, path, body)) in paths.into_iter().enumerate() {
            let result = compte_request_to(&base, "secret-key", method, path, body).await;
            if index == 4 {
                let error = format!("{:?}", result.expect_err("API rejection"));
                assert!(!error.contains("secret-key"));
            } else {
                let response = result.expect("fake API response");
                assert!(!response.to_string().contains("secret-key"));
            }
        }
        server.join().expect("local fake server");
    }
}
