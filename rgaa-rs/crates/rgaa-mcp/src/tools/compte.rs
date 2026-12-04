use crate::server::McpFailure;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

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
    pub opportunites: Vec<BriefOpportunityInput>,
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
pub struct BriefOpportunityInput {
    pub regle_id: String,
    pub offre: BriefOfferInput,
    pub actif: String,
    pub levier_id: String,
    pub pourquoi_maintenant: Option<String>,
    pub preuves: Vec<String>,
    pub impact_relecteur: Option<i32>,
    pub proposition_impact_machine: Option<i32>,
    pub prix: Option<BriefPriceInput>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BriefOfferInput {
    pub id: String,
    pub intitule: String,
    pub description: String,
    pub unite: String,
    pub validation: Option<BriefValidationInput>,
    pub prix: Option<BriefPriceInput>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BriefPriceInput {
    pub minimum: i64,
    pub maximum: i64,
    pub devise: String,
    pub validation: Option<BriefValidationInput>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BriefValidationInput {
    pub relecteur: String,
    pub date: String,
}

fn brief_validation(
    input: Option<BriefValidationInput>,
) -> Result<Option<rgaa_catalogue::Validation>, McpFailure> {
    input
        .map(|input| {
            chrono::DateTime::parse_from_rfc3339(&input.date)
                .map(|date| rgaa_catalogue::Validation {
                    relecteur: input.relecteur,
                    date: date.with_timezone(&chrono::Utc),
                })
                .map_err(|_| McpFailure::invalid("opportunity validation date must be RFC3339"))
        })
        .transpose()
}

fn brief_price(input: BriefPriceInput) -> Result<rgaa_catalogue::FourchettePrix, McpFailure> {
    Ok(rgaa_catalogue::FourchettePrix {
        minimum: input.minimum,
        maximum: input.maximum,
        devise: input.devise,
        validation: brief_validation(input.validation)?,
    })
}

#[derive(Debug, Clone, Deserialize)]
struct CompteBriefAccount {
    nom: String,
    statut: String,
    mandat_present: bool,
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
    build_compte_brief(input, account)
}

fn build_compte_brief(
    input: CompteBriefInput,
    account: CompteBriefAccount,
) -> Result<String, McpFailure> {
    let parse_date = |value: &str| {
        chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
            .map_err(|_| McpFailure::invalid("brief dates must use YYYY-MM-DD"))
    };
    let compte = rgaa_brief::Compte {
        nom: account.nom,
        prospect: account.statut == "prospect",
        mandat: account.mandat_present,
        actifs: input.actifs,
    };
    let passage = |p: BriefPassageInput| -> Result<rgaa_brief::Passage, McpFailure> {
        Ok(rgaa_brief::Passage {
            date: parse_date(&p.date)?,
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
    let opportunites = input
        .opportunites
        .into_iter()
        .map(|o| -> Result<rgaa_opportunites::Opportunite, McpFailure> {
            Ok(rgaa_opportunites::Opportunite {
                regle_id: o.regle_id,
                offre: rgaa_catalogue::Offre {
                    id: o.offre.id,
                    intitule: o.offre.intitule,
                    description: o.offre.description,
                    unite: o.offre.unite,
                    validation: brief_validation(o.offre.validation)?,
                    prix: o.offre.prix.map(brief_price).transpose()?,
                },
                actif: o.actif,
                levier_id: o.levier_id,
                pourquoi_maintenant: o.pourquoi_maintenant,
                preuves: o.preuves,
                impact_relecteur: o.impact_relecteur,
                proposition_impact_machine: o.proposition_impact_machine,
                prix: o.prix.map(brief_price).transpose()?,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rgaa_brief::assemble(
        &compte,
        &courant,
        precedent.as_ref(),
        &opportunites,
        parse_date(&input.date)?,
    )
    .to_markdown())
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
        return Err(McpFailure::execution("Compte inconnu"));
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
        assert_eq!(
            build_compte_brief(input.clone(), account.clone()).expect("brief"),
            build_compte_brief(input, account).expect("brief")
        );
    }

    #[test]
    fn brief_input_rejects_caller_supplied_mandate() {
        let input = r#"{"compte_id":"00000000-0000-0000-0000-000000000001","mandat":true,"actifs":[],"passage_courant":{"date":"2026-12-01","constats":[]},"passage_precedent":null,"opportunites":[],"date":"2026-12-04"}"#;
        assert!(serde_json::from_str::<CompteBriefInput>(input).is_err());
    }

    #[tokio::test]
    async fn brief_uses_instance_account_and_handles_missing_key_and_unknown_account() {
        use std::io::{Read, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("local listener");
        let address = listener.local_addr().expect("listener address");
        let server = std::thread::spawn(move || {
            for (status, body) in [
                (
                    "200 OK",
                    r#"{"nom":"Prospect API","statut":"prospect","mandat_present":true}"#,
                ),
                (
                    "200 OK",
                    r#"{"nom":"Prospect API","statut":"prospect","mandat_present":false}"#,
                ),
                ("404 Not Found", r#"{"message":"secret-key"}"#),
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
                assert!(request.starts_with("GET /v1/comptes/00000000-0000-0000-0000-000000000001"));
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
