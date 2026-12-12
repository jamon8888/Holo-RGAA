//! Deterministic extraction of SEO evidence from already captured HTML.

use std::collections::HashSet;

use scraper::node::Node;
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Heading {
    pub level: u8,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) struct PageContent {
    pub title: Option<String>,
    pub headings: Vec<Heading>,
    pub main_text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HtmlFieldValue {
    Text(String),
    Headings(Vec<Heading>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HtmlFieldState {
    Identique,
    RenduSeulement,
    BrutSeulement,
    Different,
    AbsentDesDeux,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct HtmlFieldComparison {
    pub field: String,
    pub raw: Option<HtmlFieldValue>,
    pub rendered: Option<HtmlFieldValue>,
    pub state: HtmlFieldState,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct HtmlComparison {
    pub fields: Vec<HtmlFieldComparison>,
    pub needs_review: bool,
    pub raw_truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct JsonLdBlock {
    /// One-based index in document order.
    pub index: usize,
    pub valid: bool,
    pub types: Vec<String>,
    pub parse_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct JsonLdSummary {
    pub blocks: Vec<JsonLdBlock>,
    pub valid_blocks: usize,
    pub types: Vec<String>,
}

pub(crate) fn extract_page_content(html: &str) -> PageContent {
    let document = Html::parse_document(html);
    let title = first_text(&document, "title");
    let heading_selector =
        Selector::parse("h1, h2, h3, h4, h5, h6").expect("static heading selector is valid");
    let headings: Vec<Heading> = document
        .select(&heading_selector)
        .filter_map(|element| {
            let level = element.value().name().as_bytes().get(1).copied()?;
            let level = level.checked_sub(b'0')?;
            let text = normalize_text(&descendant_text(&element));
            (!text.is_empty()).then_some(Heading { level, text })
        })
        .collect();
    let main_selector = Selector::parse("main").expect("static main selector is valid");
    let main_text = match document.select(&main_selector).next() {
        Some(main) => Some(normalize_text(&descendant_text(&main))).filter(|text| !text.is_empty()),
        None => first_text(&document, "article"),
    };
    PageContent {
        title,
        headings,
        main_text,
    }
}

fn first_text(document: &Html, selector: &str) -> Option<String> {
    let selector = Selector::parse(selector).expect("static content selector is valid");
    document
        .select(&selector)
        .next()
        .map(|element| normalize_text(&descendant_text(&element)))
        .filter(|text| !text.is_empty())
}

fn descendant_text(element: &scraper::ElementRef<'_>) -> String {
    element
        .descendants()
        .filter_map(|node| match node.value() {
            Node::Text(text)
                if !node.ancestors().any(|ancestor| {
                    matches!(ancestor.value(), Node::Element(element) if matches!(element.name(), "script" | "style" | "noscript" | "template"))
                }) =>
            {
                Some(text.text.as_ref())
            }
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn normalize_text(value: &str) -> String {
    let nfc: String = value.nfc().collect();
    nfc.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn rendered_page_content(value: &Value) -> Option<PageContent> {
    let title = value
        .get("title")
        .and_then(Value::as_str)
        .map(normalize_text)
        .filter(|text| !text.is_empty());
    let headings = value
        .get("headings")
        .and_then(Value::as_array)?
        .iter()
        .filter_map(|heading| {
            let level = heading.get("level")?.as_u64()?.try_into().ok()?;
            let text = normalize_text(heading.get("text")?.as_str()?);
            (!text.is_empty()).then_some(Heading { level, text })
        })
        .collect();
    let main_text = value
        .get("main_text")
        .and_then(Value::as_str)
        .map(normalize_text)
        .filter(|text| !text.is_empty());
    Some(PageContent {
        title,
        headings,
        main_text,
    })
}

pub(crate) fn compare_page_content(
    raw: Option<PageContent>,
    raw_truncated: bool,
    rendered: Option<PageContent>,
) -> HtmlComparison {
    let raw_capture_missing = raw.is_none();
    let rendered_capture_missing = rendered.is_none();
    let raw = raw.unwrap_or_default();
    let rendered = rendered.unwrap_or_default();
    let fields = [
        (
            "title",
            raw.title.map(HtmlFieldValue::Text),
            rendered.title.map(HtmlFieldValue::Text),
        ),
        (
            "headings",
            (!raw.headings.is_empty()).then_some(HtmlFieldValue::Headings(raw.headings)),
            (!rendered.headings.is_empty()).then_some(HtmlFieldValue::Headings(rendered.headings)),
        ),
        (
            "main_text",
            raw.main_text.map(HtmlFieldValue::Text),
            rendered.main_text.map(HtmlFieldValue::Text),
        ),
    ]
    .into_iter()
    .map(|(field, raw, rendered)| {
        let state = match (&raw, &rendered) {
            (Some(raw), Some(rendered)) if raw == rendered => HtmlFieldState::Identique,
            (Some(_), Some(_)) => HtmlFieldState::Different,
            (None, Some(_)) => HtmlFieldState::RenduSeulement,
            (Some(_), None) => HtmlFieldState::BrutSeulement,
            (None, None) => HtmlFieldState::AbsentDesDeux,
        };
        HtmlFieldComparison {
            field: field.into(),
            raw,
            rendered,
            state,
        }
    })
    .collect::<Vec<_>>();
    let all_absent = fields
        .iter()
        .all(|field| field.state == HtmlFieldState::AbsentDesDeux);
    HtmlComparison {
        fields,
        needs_review: raw_truncated
            || all_absent
            || raw_capture_missing
            || rendered_capture_missing,
        raw_truncated,
    }
}

pub(crate) fn extract_json_ld_bodies(bodies: &[String]) -> JsonLdSummary {
    let mut seen = HashSet::new();
    let mut all_types = Vec::new();
    let blocks: Vec<JsonLdBlock> = bodies
        .iter()
        .enumerate()
        .map(
            |(index, element)| match serde_json::from_str::<Value>(element) {
                Ok(value) => {
                    let mut types = Vec::new();
                    collect_types(&value, &mut types, &mut HashSet::new());
                    JsonLdBlock {
                        index: index + 1,
                        valid: true,
                        types,
                        parse_error: None,
                    }
                }
                Err(error) => JsonLdBlock {
                    index: index + 1,
                    valid: false,
                    types: Vec::new(),
                    parse_error: Some(error.to_string()),
                },
            },
        )
        .inspect(|block| {
            for kind in &block.types {
                if seen.insert(kind.clone()) {
                    all_types.push(kind.clone());
                }
            }
        })
        .collect();
    let valid_blocks = blocks.iter().filter(|block| block.valid).count();
    JsonLdSummary {
        blocks,
        valid_blocks,
        types: all_types,
    }
}

fn collect_types(value: &Value, output: &mut Vec<String>, seen: &mut HashSet<String>) {
    match value {
        Value::Array(values) => {
            for value in values {
                collect_types(value, output, seen);
            }
        }
        Value::Object(object) => {
            if let Some(type_value) = object.get("@type") {
                let values: Vec<&str> = match type_value {
                    Value::String(value) => vec![value],
                    Value::Array(values) => values.iter().filter_map(Value::as_str).collect(),
                    _ => Vec::new(),
                };
                for value in values {
                    if seen.insert(value.to_owned()) {
                        output.push(value.to_owned());
                    }
                }
            }
            for child in object.values() {
                collect_types(child, output, seen);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extrait_et_normalise_le_html_brut() {
        let page = extract_page_content(
            "<title> Cafe&#x301;  &amp; thé </title><main><h1> Titre </h1><p>un   deux</p></main>",
        );
        assert_eq!(page.title.as_deref(), Some("Café & thé"));
        assert_eq!(
            page.headings,
            [Heading {
                level: 1,
                text: "Titre".into()
            }]
        );
        assert_eq!(page.main_text.as_deref(), Some("Titre un deux"));
    }

    #[test]
    fn exclut_les_sous_arbres_non_visibles_du_contenu_brut() {
        let page = extract_page_content(
            "<main><p>contenu réel</p><script>faux contenu</script><style>faux style</style><noscript>faux noscript</noscript><template>faux modèle</template></main>",
        );
        assert_eq!(page.main_text.as_deref(), Some("contenu réel"));
    }

    #[test]
    fn compare_champs_brut_rendu_et_capture_incomplete() {
        let raw = PageContent {
            title: Some("Même".into()),
            headings: vec![],
            main_text: Some("Brut".into()),
        };
        let rendered = PageContent {
            title: Some("Même".into()),
            headings: vec![Heading {
                level: 1,
                text: "JS".into(),
            }],
            main_text: Some("Rendu".into()),
        };
        let comparison = compare_page_content(Some(raw), true, Some(rendered));
        assert_eq!(comparison.fields[0].state, HtmlFieldState::Identique);
        assert_eq!(comparison.fields[1].state, HtmlFieldState::RenduSeulement);
        assert_eq!(comparison.fields[2].state, HtmlFieldState::Different);
        assert!(comparison.needs_review && comparison.raw_truncated);

        let missing = compare_page_content(None, false, None);
        assert!(missing.needs_review);
        assert!(missing
            .fields
            .iter()
            .all(|field| field.state == HtmlFieldState::AbsentDesDeux));
    }

    #[test]
    fn parse_json_ld_recursif_et_conserve_erreurs_par_bloc() {
        let summary = extract_json_ld_bodies(&[
            r#"{"@graph":[{"@type":"Organization"},{"@type":["WebSite","Organization"]}]}"#.into(),
            "{malformed".into(),
        ]);
        assert_eq!(summary.valid_blocks, 1);
        assert_eq!(summary.types, ["Organization", "WebSite"]);
        assert!(summary.blocks[0].valid);
        assert!(!summary.blocks[1].valid);
        assert!(summary.blocks[1].parse_error.is_some());
    }
}
