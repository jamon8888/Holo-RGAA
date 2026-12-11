//! Inventaire passif des actifs visibles dans les pages déjà collectées.

use crate::{public_http_url, PageSummary};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use url::Url;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Ord, PartialOrd)]
pub struct Asset {
    pub url: String,
    pub kind: AssetKind,
    /// Version seulement si elle est explicitement exposée par le document.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Ord, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    Site,
    Subdomain,
    Document,
    Video,
    AiAssistant,
    Tool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AssetInventory {
    pub assets: Vec<Asset>,
}

/// Coverage of an expected account inventory by assets found during crawling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssetCoverage {
    pub expected: usize,
    pub matched: usize,
}

impl AssetCoverage {
    /// Percentage rounded down, with an empty expectation treated as complete.
    #[must_use]
    pub fn percent(self) -> usize {
        self.matched
            .saturating_mul(100)
            .checked_div(self.expected)
            .unwrap_or(100)
    }

    #[must_use]
    pub fn meets(self, minimum_percent: usize) -> bool {
        self.percent() >= minimum_percent
    }
}

/// Measures how many expected assets were found by the passive crawler.
#[must_use]
pub fn measure_coverage(expected: &[Asset], actual: &AssetInventory) -> AssetCoverage {
    let expected: BTreeSet<_> = expected.iter().collect();
    let actual: BTreeSet<_> = actual.assets.iter().collect();
    AssetCoverage {
        expected: expected.len(),
        matched: expected.intersection(&actual).count(),
    }
}

/// Builds an inventory from pages returned by the passive crawler.
///
/// Private, malformed, and non-HTTP URLs are ignored; the crawler remains the
/// component responsible for fetching pages and enforcing robots.txt.
pub fn inventory(pages: &[PageSummary]) -> AssetInventory {
    let mut assets = BTreeSet::new();
    for page in pages {
        if !public_http_url(&page.url) {
            continue;
        }
        let Ok(page_url) = Url::parse(&page.url) else {
            continue;
        };
        let Some(host) = page_url.host_str() else {
            continue;
        };
        let root = registrable_host(&page_url);
        assets.insert(Asset {
            url: page_url.origin().ascii_serialization(),
            kind: AssetKind::Site,
            version: None,
        });
        assets.insert(Asset {
            url: host.to_owned(),
            kind: AssetKind::Subdomain,
            version: None,
        });

        for link in page.links.iter().chain(extract_urls(&page.html).iter()) {
            let Some(url) = absolute_url(&page_url, link) else {
                continue;
            };
            if !public_http_url(url.as_str()) {
                continue;
            }
            if let Some(link_host) = url.host_str() {
                if registrable_host(&url) == root {
                    assets.insert(Asset {
                        url: link_host.to_owned(),
                        kind: AssetKind::Subdomain,
                        version: None,
                    });
                }
            }
            let lower = url.path().to_ascii_lowercase();
            if document_extension(&lower) {
                assets.insert(Asset {
                    url: url.to_string(),
                    kind: AssetKind::Document,
                    version: None,
                });
            } else if video_extension(&lower) {
                assets.insert(Asset {
                    url: url.to_string(),
                    kind: AssetKind::Video,
                    version: None,
                });
            }
        }
        let lower_html = page.html.to_ascii_lowercase();
        for marker in [
            "chatbot",
            "assistant",
            "intercom",
            "dialogflow",
            "botpress",
            "crisp",
            "tawk.to",
            "chatwoot",
        ] {
            if lower_html.contains(marker) {
                assets.insert(Asset {
                    url: page.url.clone(),
                    kind: AssetKind::AiAssistant,
                    version: None,
                });
                break;
            }
        }
        for tool in [
            "wordpress",
            "drupal",
            "joomla",
            "jquery",
            "react",
            "vue",
            "angular",
        ] {
            if lower_html.contains(tool) {
                assets.insert(Asset {
                    url: page.url.clone(),
                    kind: AssetKind::Tool,
                    version: None,
                });
            }
        }
    }
    AssetInventory {
        assets: assets.into_iter().collect(),
    }
}

fn absolute_url(base: &Url, raw: &str) -> Option<Url> {
    base.join(raw)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
}

fn extract_urls(html: &str) -> Vec<String> {
    html.split(['"', '\''])
        .filter(|part| {
            part.starts_with("http://")
                || part.starts_with("https://")
                || part.starts_with('/')
                || part.starts_with("//")
        })
        .map(str::to_owned)
        .collect()
}

/// Registrable domain per the Public Suffix List (`example.co.uk`, not
/// `co.uk`); IP literals and unlisted hosts are their own root.
fn registrable_host(url: &Url) -> String {
    match url.host() {
        Some(url::Host::Domain(host)) => {
            let host = host.trim_end_matches('.');
            psl::domain_str(host).unwrap_or(host).to_owned()
        }
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

fn document_extension(path: &str) -> bool {
    [
        ".pdf", ".doc", ".docx", ".xls", ".xlsx", ".ppt", ".pptx", ".odt",
    ]
    .iter()
    .any(|ext| path.ends_with(ext))
}

fn video_extension(path: &str) -> bool {
    [".mp4", ".webm", ".mov", ".m4v", ".ogv"]
        .iter()
        .any(|ext| path.ends_with(ext))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_is_passive_and_does_not_invent_versions() {
        let pages = vec![PageSummary {
            url: "https://www.example.test/".into(),
            html: r#"<script src="/app.js"></script><div id="chatbot"></div><a href="/guide.pdf">guide</a><video src="/intro.mp4"></video>"#.into(),
            links: vec!["https://blog.example.test/post".into()],
            status_code: 200,
            truncated: false,
        }];
        let result = inventory(&pages);
        assert!(result.assets.iter().any(|a| a.kind == AssetKind::Document));
        assert!(result.assets.iter().any(|a| a.kind == AssetKind::Video));
        assert!(result
            .assets
            .iter()
            .any(|a| a.kind == AssetKind::AiAssistant));
        assert!(result.assets.iter().all(|a| a.version.is_none()));
    }

    #[test]
    fn subdomains_follow_the_public_suffix_list() {
        let page = |url: &str, links: &[&str]| PageSummary {
            url: url.into(),
            html: String::new(),
            links: links.iter().map(|l| (*l).into()).collect(),
            status_code: 200,
            truncated: false,
        };
        let subdomains = |pages: &[PageSummary]| -> Vec<String> {
            inventory(pages)
                .assets
                .into_iter()
                .filter(|a| a.kind == AssetKind::Subdomain)
                .map(|a| a.url)
                .collect()
        };
        // Another organisation under the same public suffix is not ours.
        let co_uk = subdomains(&[page(
            "https://www.example.co.uk/",
            &["https://blog.example.co.uk/", "https://other.co.uk/"],
        )]);
        assert!(co_uk.contains(&"blog.example.co.uk".to_owned()));
        assert!(!co_uk.contains(&"other.co.uk".to_owned()));
        // IP literals are never grouped by their last two octets.
        let ip = subdomains(&[page("http://93.184.216.34/", &["http://8.8.216.34/"])]);
        assert_eq!(ip, vec!["93.184.216.34".to_owned()]);
    }

    #[test]
    fn private_pages_are_rejected_by_the_existing_egress_guard() {
        let page = PageSummary {
            url: "http://127.0.0.1/".into(),
            html: "<a href='/x.pdf'>x</a>".into(),
            links: vec![],
            status_code: 200,
            truncated: false,
        };
        assert!(inventory(&[page]).assets.is_empty());
    }

    #[test]
    fn golden_account_inventory_meets_ninety_percent_gate() {
        let expected: Vec<_> = (0..10)
            .map(|index| Asset {
                url: format!("https://example.test/{index}.pdf"),
                kind: AssetKind::Document,
                version: None,
            })
            .collect();
        let page = PageSummary {
            url: "https://example.test/".into(),
            html: expected
                .iter()
                .take(9)
                .map(|asset| format!("<a href=\"{}\">document</a>", asset.url))
                .collect(),
            links: Vec::new(),
            status_code: 200,
            truncated: false,
        };
        let coverage = measure_coverage(&expected, &inventory(&[page]));
        assert_eq!(
            coverage,
            AssetCoverage {
                expected: 10,
                matched: 9
            }
        );
        assert!(coverage.meets(90));
    }
}
