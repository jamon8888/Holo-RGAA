use std::collections::HashMap;
use std::sync::OnceLock;

/// Themes the table covers, and criteria per theme.
const THEMES: usize = 13;
const CRITERIA_PER_THEME: usize = 15;

/// The ids the table is keyed by: all 13 themes × criteria 1-15, formatted once per
/// process. The table itself is per-page, but its keys never change, so an audit no
/// longer allocates 195 strings to say "everything is applicable" before narrowing.
fn table_ids() -> &'static [String] {
    static IDS: OnceLock<Vec<String>> = OnceLock::new();
    IDS.get_or_init(|| {
        (1..=THEMES)
            .flat_map(|theme| (1..=CRITERIA_PER_THEME).map(move |crit| format!("{theme}.{crit}")))
            .collect()
    })
}

/// `"{theme}.{crit}"` from the id table, by position — no formatting, and no
/// scan. `None` outside the table's range, which is also what the pre-index
/// behavior amounted to: a key no caller of this map ever asks about.
fn table_id(theme: usize, crit: usize) -> Option<&'static str> {
    if theme == 0 || theme > THEMES || crit == 0 || crit > CRITERIA_PER_THEME {
        return None;
    }
    table_ids()
        .get((theme - 1) * CRITERIA_PER_THEME + (crit - 1))
        .map(String::as_str)
}

/// An absent field is *not* evidence of absence: only a capture that explicitly
/// reported an empty list can support inapplicability. Keeping this distinction
/// stops a context without tables (or without any capture at all) from silently
/// marking 5.1–5.8 non applicable.
fn explicitly_empty(page_context: &serde_json::Value, key: &str) -> bool {
    page_context
        .get(key)
        .and_then(serde_json::Value::as_array)
        .is_some_and(Vec::is_empty)
}

/// Arrays that may carry a DOM element under several field names. The page
/// context script emits `nodes`, `components`, `images_for_plugins`, `images`,
/// `media`, `forms` and `landmarks`; a criterion is applicable as soon as any
/// of these carries the content whose absence would justify `NotApplicable`.
fn element_arrays(page_context: &serde_json::Value) -> impl Iterator<Item = &serde_json::Value> {
    const ARRAYS: &[&str] = &[
        "nodes",
        "elements",
        "components",
        "images_for_plugins",
        "images",
        "media",
        "forms",
        "tables",
        "iframes",
        "landmarks",
    ];
    ARRAYS
        .iter()
        .filter_map(|key| page_context.get(*key))
        .filter_map(serde_json::Value::as_array)
        .flat_map(|array| array.iter())
}

fn entry_has_tag(entry: &serde_json::Value, tags: &[&str]) -> bool {
    ["tag", "type_noeud", "carrier", "media_type"]
        .iter()
        .filter_map(|key| entry.get(*key))
        .filter_map(serde_json::Value::as_str)
        .any(|tag| tags.contains(&tag))
}

fn entry_has_role(entry: &serde_json::Value, roles: &[&str]) -> bool {
    entry
        .get("role")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|role| roles.contains(&role))
}

fn carrier_present(page_context: &serde_json::Value, tags: &[&str], roles: &[&str]) -> bool {
    element_arrays(page_context).any(|entry| {
        entry_has_tag(entry, tags)
            || entry_has_role(entry, roles)
            || ["selecteur", "selector", "target", "xpath"]
                .iter()
                .filter_map(|key| entry.get(*key))
                .filter_map(serde_json::Value::as_str)
                .any(|selector| tags.iter().any(|tag| selector.starts_with(tag)))
    })
}

const IMAGE_CARRIERS: &[&str] = &[
    "img",
    "area",
    "svg",
    "canvas",
    "object",
    "embed",
    "input[type=image]",
];
const IMAGE_ROLES: &[&str] = &["img"];
const TABLE_CARRIERS: &[&str] = &["table"];
const TABLE_ROLES: &[&str] = &["table"];
const FORM_CARRIERS: &[&str] = &["form", "input", "select", "textarea", "button"];
const FORM_ROLES: &[&str] = &[
    "textbox",
    "searchbox",
    "combobox",
    "listbox",
    "checkbox",
    "radio",
    "button",
    "slider",
    "spinbutton",
];
const MEDIA_CARRIERS: &[&str] = &[
    "video", "audio", "object", "embed", "iframe", "svg", "canvas",
];
const IFRAME_CARRIERS: &[&str] = &["iframe"];

/// Detect which RGAA criteria are not applicable based on *observed* page context.
///
/// Returns a map `criterion_id -> applicable` where `false` means Not Applicable.
/// A criterion is only marked non applicable when the capture explicitly reported
/// that its trigger content is absent and no other captured element contradicts
/// that observation. Missing or partial captures leave the criterion applicable.
pub fn detect_na(page_context: &serde_json::Value) -> HashMap<&'static str, bool> {
    // Default: assume all criteria are applicable.
    let mut applicable: HashMap<&'static str, bool> =
        table_ids().iter().map(|id| (id.as_str(), true)).collect();

    // Narrowing below re-inserts under the *same* key the default pass created,
    // taken from the id table by position.
    let mut mark_na = |theme: usize, crit: usize| {
        if let Some(id) = table_id(theme, crit) {
            applicable.insert(id, false);
        }
    };

    // 1.x image criteria 1.1-1.9, including CAPTCHA images and image carriers
    // that the `images` array itself does not list (`role="img"` in particular).
    if explicitly_empty(page_context, "images")
        && !carrier_present(page_context, IMAGE_CARRIERS, IMAGE_ROLES)
    {
        for crit in 1..=9 {
            mark_na(1, crit);
        }
    }

    // 11.x form criteria 11.1-11.13. An empty `forms` array alone is not enough:
    // a field or button outside a `<form>` still makes 11.1/11.2/11.9/11.13
    // applicable, so its presence keeps the whole theme open.
    if explicitly_empty(page_context, "forms")
        && !carrier_present(page_context, FORM_CARRIERS, FORM_ROLES)
    {
        for crit in 1..=13 {
            mark_na(11, crit);
        }
    }

    // 5.x table criteria 5.1-5.8. `tables` is the explicit capture of table
    // elements; `landmarks` may corroborate it but its absence never proves it.
    if explicitly_empty(page_context, "tables")
        && !carrier_present(page_context, TABLE_CARRIERS, TABLE_ROLES)
    {
        for crit in 1..=8 {
            mark_na(5, crit);
        }
    }

    // 2.1 frames.
    if explicitly_empty(page_context, "iframes")
        && !carrier_present(page_context, IFRAME_CARRIERS, &[])
    {
        mark_na(2, 1);
    }

    // 4.x media criteria 4.1-4.13, temporal (video/audio) and non temporal
    // (object/embed/svg/canvas) alike.
    if explicitly_empty(page_context, "media")
        && !carrier_present(page_context, MEDIA_CARRIERS, &[])
    {
        for crit in 1..=13 {
            mark_na(4, crit);
        }
    }

    applicable
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Native `<table>` elements carry no `role`, and the landmark list never
    /// includes them, so theme 5 was NA on every page — the enrollment table
    /// of Accessible University's `before.html` included. The extractor's
    /// `tables` list decides.
    #[test]
    fn native_tables_keep_theme_5_applicable() {
        let context = serde_json::json!({
            "landmarks": [{"tag": "main", "role": "main"}],
            "tables": [{"rows": 4, "cols": 3, "header_cells": 0}]
        });
        let na = detect_na(&context);
        for crit in 1..=8 {
            let id = format!("5.{crit}");
            assert_eq!(
                na.get(id.as_str()),
                Some(&true),
                "{id} must stay applicable"
            );
        }
    }

    #[test]
    fn test_na_detection_no_images() {
        let context = serde_json::json!({
            "images": [],
            "forms": [],
            "iframes": [],
            "media": [],
            "tables": [],
            "landmarks": []
        });
        let na = detect_na(&context);
        assert_eq!(na.get("1.1"), Some(&false));
        assert_eq!(na.get("1.2"), Some(&false));
        assert_eq!(na.get("1.9"), Some(&false));
        // forms also absent
        assert_eq!(na.get("11.1"), Some(&false));
        // tables absent
        assert_eq!(na.get("5.1"), Some(&false));
        // iframes absent
        assert_eq!(na.get("2.1"), Some(&false));
        // media absent
        assert_eq!(na.get("4.1"), Some(&false));
    }

    #[test]
    fn test_na_detection_with_images() {
        let context = serde_json::json!({
            "images": [{"src": "test.png", "alt": "test"}],
            "forms": [],
            "iframes": [],
            "media": [],
            "tables": [],
            "landmarks": []
        });
        let na = detect_na(&context);
        assert_eq!(na.get("1.1"), Some(&true));
        assert_eq!(na.get("1.9"), Some(&true));
        // others still NA
        assert_eq!(na.get("11.1"), Some(&false));
    }

    #[test]
    fn test_na_detection_tables_via_landmarks() {
        let context = serde_json::json!({
            "images": [{"src": "a.png"}],
            "forms": [{"id":"f1"}],
            "iframes": [{"src":"i.html"}],
            "media": [{"media_type":"video"}],
            "tables": [{"tag":"table"}],
            "landmarks": [
                {"tag":"main","role":"main"},
                {"tag":"div","role":"table","label":"Data"}
            ]
        });
        let na = detect_na(&context);
        assert_eq!(na.get("5.1"), Some(&true));
        assert_eq!(na.get("5.8"), Some(&true));
        assert_eq!(na.get("2.1"), Some(&true));
        assert_eq!(na.get("4.1"), Some(&true));
        assert_eq!(na.get("11.1"), Some(&true));
    }

    #[test]
    fn test_na_detection_no_tables() {
        let context = serde_json::json!({
            "images": [{"src":"a.png"}],
            "forms": [{"id":"f1"}],
            "iframes": [{"src":"i.html"}],
            "media": [{"media_type":"video"}],
            "tables": [],
            "landmarks": [
                {"tag":"main","role":"main"}
            ]
        });
        let na = detect_na(&context);
        assert_eq!(na.get("5.1"), Some(&false));
        assert_eq!(na.get("5.8"), Some(&false));
    }

    /// A missing capture is not an observation of absence: 5.1–5.8 used to be
    /// marked non applicable on every page because the context never emitted
    /// table landmarks at all.
    #[test]
    fn missing_capture_does_not_establish_inapplicability() {
        let na = detect_na(&serde_json::json!({}));
        for id in ["1.1", "2.1", "4.1", "5.1", "5.8", "11.1", "11.13"] {
            assert_eq!(na.get(id), Some(&true), "{id} has no absence evidence");
        }
        assert_eq!(na.get("3.2"), Some(&true));
        assert_eq!(na.get("6.1"), Some(&true));
        assert_eq!(na.len(), THEMES * CRITERIA_PER_THEME);
    }

    /// The context lists no tables but a `role="table"` landmark was captured:
    /// the contradicting observation wins over the empty list.
    #[test]
    fn captured_table_role_keeps_5_x_applicable() {
        let context = serde_json::json!({
            "tables": [],
            "landmarks": [{"tag":"div","role":"table"}]
        });
        let na = detect_na(&context);
        assert_eq!(na.get("5.1"), Some(&true));
        assert_eq!(na.get("5.8"), Some(&true));
    }

    /// A field outside a `<form>` is still a form field: the old `forms`-only
    /// rule wrongly closed 11.x on such pages.
    #[test]
    fn orphan_form_field_keeps_11_x_applicable() {
        let context = serde_json::json!({
            "forms": [],
            "components": [{"target":"input#search","xpath":"//input"}]
        });
        let na = detect_na(&context);
        assert_eq!(na.get("11.1"), Some(&true));
        assert_eq!(na.get("11.13"), Some(&true));
    }

    /// A plain form input is not an `input[type=image]`: it keeps 11.x open
    /// without inventing an image carrier for 1.x.
    #[test]
    fn ordinary_input_is_not_an_image_carrier() {
        let context = serde_json::json!({
            "images": [],
            "components": [{"target":"input#q","xpath":"//input"}]
        });
        let na = detect_na(&context);
        assert_eq!(na.get("11.1"), Some(&true));
        assert_eq!(na.get("1.1"), Some(&false));
    }

    #[test]
    fn image_input_does_not_make_empty_table_capture_applicable() {
        let context = serde_json::json!({
            "images": [{"tag":"input[type=image]", "input_type":"image"}],
            "tables": []
        });
        let na = detect_na(&context);
        assert_eq!(na.get("1.1"), Some(&true));
        assert_eq!(na.get("5.1"), Some(&false));
    }

    /// `role="img"` is an image carrier even when the dedicated `images` array
    /// is empty; likewise object/embed/svg are non temporal media.
    #[test]
    fn alternate_carriers_keep_image_and_media_criteria_applicable() {
        let context = serde_json::json!({
            "images": [],
            "media": [],
            "nodes": [
                {"tag":"div","role":"img"},
                {"tag":"object"}
            ]
        });
        let na = detect_na(&context);
        assert_eq!(na.get("1.1"), Some(&true));
        assert_eq!(na.get("4.8"), Some(&true));
        assert_eq!(na.get("4.12"), Some(&true));
    }

    /// The keys are formatted once per process and handed out by position, so
    /// narrowing a criterion must land on the key the default pass created
    /// rather than add a second one (#43).
    #[test]
    fn narrowing_reuses_the_default_keys() {
        let empty = detect_na(&serde_json::json!({}));
        let full = detect_na(&serde_json::json!({
            "images":[{"src":"a.png"}],
            "forms":[{"id":"f1"}],
            "iframes":[{"src":"i.html"}],
            "media":[{"media_type":"video"}],
            "tables":[{"tag":"table"}]
        }));
        assert_eq!(empty.len(), THEMES * CRITERIA_PER_THEME);
        assert_eq!(empty.len(), full.len());

        // The audit path looks a criterion up by its owned `criterion_id`.
        let owned = String::from("1.1");
        assert_eq!(empty.get(owned.as_str()), Some(&true));
        assert_eq!(full.get(owned.as_str()), Some(&true));

        let mut ids: Vec<&str> = empty.keys().copied().collect();
        ids.sort_unstable();
        let mut expected: Vec<&str> = table_ids().iter().map(String::as_str).collect();
        expected.sort_unstable();
        assert_eq!(ids, expected);
    }
}
