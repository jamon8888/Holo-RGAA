//! Final-URL guard for browser captures.
//!
//! The API checks the URL it is given, but a public page can redirect the browser to a
//! private address (cloud metadata, an internal service). The page context records the URL
//! the browser ended on (`page.url`); a capture that ended somewhere private is dropped before
//! its content can reach a result.
//!
//! shortcut: this checks where the page ended, not the sub-requests it made on the way, and a
//! host that answers "public" here and "private" to the browser is not caught. Block private
//! ranges at the network level where the browser runs; this is the second line.

use std::collections::HashMap;
use std::net::IpAddr;

use rgaa_spider::{forbidden_domain, is_forbidden_ip};

/// Whether the browser may have ended on `raw`. Fails closed on anything unparsable or unresolvable.
pub async fn final_url_is_public(raw: &str) -> bool {
    let Ok(url) = url::Url::parse(raw) else {
        return false;
    };
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    match url.host() {
        Some(url::Host::Ipv4(ip)) => !is_forbidden_ip(IpAddr::V4(ip)),
        Some(url::Host::Ipv6(ip)) => !is_forbidden_ip(IpAddr::V6(ip)),
        Some(url::Host::Domain(host)) => {
            if forbidden_domain(host) {
                return false;
            }
            // Always Some for http(s); fail closed if it ever is not.
            let Some(port) = url.port_or_known_default() else {
                return false;
            };
            // Fail closed on a lookup error too: a name we cannot resolve is not known to be
            // public, and a caller who can make resolution fail must not get a free pass.
            // The cost is a dropped capture during a DNS outage, reported by the warning below.
            match tokio::net::lookup_host((host, port)).await {
                Ok(addrs) => {
                    let addrs: Vec<_> = addrs.collect();
                    !addrs.is_empty() && addrs.iter().all(|a| !is_forbidden_ip(a.ip()))
                }
                Err(_) => false,
            }
        }
        None => false,
    }
}

/// Removes every capture whose final URL (`page.url`) is not public. A capture with no
/// `page.url` is kept: older snapshots do not carry one.
pub async fn retain_public_captures(contexts: &mut HashMap<String, serde_json::Value>) {
    let mut refused = Vec::new();
    for (requested, ctx) in contexts.iter() {
        if let Some(final_url) = ctx.pointer("/page/url").and_then(|v| v.as_str()) {
            if !final_url_is_public(final_url).await {
                refused.push(requested.clone());
            }
        }
    }
    for requested in refused {
        tracing::warn!(requested = %requested, "browser ended on a non-public URL; capture dropped");
        contexts.remove(&requested);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn refuses_private_final_urls() {
        for url in [
            "http://169.254.169.254/latest/meta-data/",
            "http://127.0.0.1:8080/",
            "http://[::1]/",
            "http://10.0.0.5/",
            "http://metadata.google.internal/",
            "file:///etc/passwd",
            "not a url",
        ] {
            assert!(!final_url_is_public(url).await, "{url}");
        }
        assert!(final_url_is_public("https://1.1.1.1/").await);
    }

    #[tokio::test]
    async fn drops_a_capture_that_was_redirected_to_a_private_address() {
        let mut contexts = HashMap::from([
            (
                "https://public.example/".to_string(),
                json!({"page": {"url": "http://169.254.169.254/latest/meta-data/"}}),
            ),
            (
                "https://1.1.1.1/".to_string(),
                json!({"page": {"url": "https://1.1.1.1/"}}),
            ),
            (
                "https://no-final.example/".to_string(),
                json!({"title": "x"}),
            ),
        ]);
        retain_public_captures(&mut contexts).await;
        assert!(!contexts.contains_key("https://public.example/"));
        assert!(contexts.contains_key("https://1.1.1.1/"));
        assert!(contexts.contains_key("https://no-final.example/"));
    }
}
