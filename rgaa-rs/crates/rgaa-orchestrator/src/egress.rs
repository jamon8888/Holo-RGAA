//! Shared audit URL policy and final-URL guard for browser captures.
//!
//! The API checks the URL it is given, but a public page can redirect the browser to a
//! private address (cloud metadata, an internal service). The page context records the URL
//! the browser ended on (`page.url`); a capture that ended somewhere private is dropped before
//! its content can reach a result.
//!
//! shortcut: Obscura's audit path does not wire a pre-request CDP interception hook, so a public
//! URL that redirects or loads subresources from private addresses can reach them before this
//! final-URL check drops the capture. DNS can also change between validation and browser connect.
//! Add browser-side interception or connection pinning when the substrate exposes a safe hook.

use std::collections::HashMap;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use rgaa_core::RgaaError;
use rgaa_spider::{forbidden_domain, is_forbidden_ip};

/// Longest URL accepted for an audit.
pub const MAX_AUDIT_URL_LEN: usize = 2048;

/// Shared initial-URL policy for `/audit` and MCP `analyze`.
///
/// # Errors
/// Returns [`RgaaError::Egress`] when the URL is malformed, too long, contains credentials,
/// uses a non-HTTP(S) scheme, or resolves to a non-public address.
#[must_use = "validate the URL before navigating the browser"]
pub async fn validate_audit_url(raw: &str) -> rgaa_core::Result<()> {
    if raw.is_empty() || raw.len() > MAX_AUDIT_URL_LEN {
        return Err(RgaaError::Egress("audit URL is not public".into()));
    }
    let url = url::Url::parse(raw).map_err(|_| RgaaError::Egress("invalid audit URL".into()))?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || !final_url_is_public(raw).await
    {
        return Err(RgaaError::Egress("audit URL is not public".into()));
    }
    Ok(())
}

/// One DNS lookup must not hold a batch for long: a resolver that does not answer is treated
/// like one that refuses (fail closed).
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(5);

/// Answers already found in this pass, by host and port: most captures of a batch end on the
/// same few hosts, so each is resolved once.
type HostCache = HashMap<(String, u16), bool>;

/// Whether the browser may have ended on `raw`. Fails closed on anything unparsable or unresolvable.
pub async fn final_url_is_public(raw: &str) -> bool {
    final_url_is_public_cached(
        &url::Url::parse(raw),
        &mut HostCache::new(),
        tokio::net::lookup_host,
    )
    .await
}

/// `lookup` is always `tokio::net::lookup_host` outside tests, which pass their own to observe
/// whether a name was resolved at all. The caller owns the parsed URL so that `'a` can name the
/// borrow of the host that `lookup` receives.
async fn final_url_is_public_cached<'a, F, I>(
    parsed: &'a Result<url::Url, url::ParseError>,
    cache: &mut HostCache,
    lookup: impl FnOnce((&'a str, u16)) -> F,
) -> bool
where
    F: Future<Output = std::io::Result<I>>,
    I: Iterator<Item = SocketAddr>,
{
    let Ok(url) = parsed else {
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
            if let Some(&known) = cache.get(&(host.to_string(), port)) {
                return known;
            }
            // Fail closed on a lookup error or a timeout too: a name we cannot resolve is not
            // known to be public, and a caller who can make resolution fail must not get a free
            // pass. The cost is a dropped capture during a DNS outage, reported by the warning
            // in `retain_public_captures`.
            let public = match tokio::time::timeout(LOOKUP_TIMEOUT, lookup((host, port))).await {
                Ok(Ok(addrs)) => {
                    let addrs: Vec<_> = addrs.collect();
                    !addrs.is_empty() && addrs.iter().all(|a| !is_forbidden_ip(a.ip()))
                }
                _ => false,
            };
            cache.insert((host.to_string(), port), public);
            public
        }
        None => false,
    }
}

/// Removes every capture whose final URL (`page.url`) is not public. A capture with no
/// `page.url` is kept: older snapshots do not carry one.
pub async fn retain_public_captures(contexts: &mut HashMap<String, serde_json::Value>) {
    let mut refused = Vec::new();
    let mut cache = HostCache::new();
    for (requested, ctx) in contexts.iter() {
        if let Some(final_url) = ctx.pointer("/page/url").and_then(|v| v.as_str()) {
            if !final_url_is_public_cached(
                &url::Url::parse(final_url),
                &mut cache,
                tokio::net::lookup_host,
            )
            .await
            {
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
    async fn drops_a_public_url_capture_that_redirected_to_a_private_address() {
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

    #[tokio::test]
    async fn shared_audit_policy_rejects_loopback_before_navigation() {
        assert!(validate_audit_url("http://127.0.0.1:8080/").await.is_err());
        assert!(validate_audit_url("http://[::1]/").await.is_err());
        for url in [
            "http://localhost/",
            "http://metadata/",
            "http://metadata.google.internal/",
            "http://example.local/",
            "http://example.internal/",
        ] {
            assert!(validate_audit_url(url).await.is_err(), "{url}");
        }
    }

    #[tokio::test]
    async fn forbidden_domains_are_refused_without_a_dns_lookup() {
        // The fake resolver answers with a public address, so only the name check can refuse.
        // The allowed name proves the fake is really the resolver in use.
        for (url, allowed) in [
            ("https://public.example/", true),
            ("http://localhost/", false),
            ("http://app.localhost/", false),
            ("http://metadata/", false),
            ("http://metadata.google.internal/", false),
            ("http://example.local/", false),
            ("http://example.internal/", false),
        ] {
            let mut looked_up = false;
            let public = final_url_is_public_cached(
                &url::Url::parse(url),
                &mut HostCache::new(),
                |(_, port)| {
                    looked_up = true;
                    let addr = SocketAddr::from(([1, 1, 1, 1], port));
                    std::future::ready(Ok(std::iter::once(addr)))
                },
            )
            .await;
            assert_eq!((public, looked_up), (allowed, allowed), "{url}");
        }
    }

    #[tokio::test]
    async fn many_captures_on_one_unresolvable_host_are_all_dropped_and_resolved_once() {
        // `.invalid` never resolves (RFC 6761): every capture on it is dropped, and the second
        // and later ones are answered from the cache, so the whole pass stays fast.
        let mut contexts: HashMap<String, serde_json::Value> = (0..50)
            .map(|i| {
                (
                    format!("https://page{i}.example/"),
                    json!({"page": {"url": format!("https://nowhere.invalid/{i}")}}),
                )
            })
            .collect();
        let started = std::time::Instant::now();
        retain_public_captures(&mut contexts).await;
        assert!(contexts.is_empty());
        assert!(
            started.elapsed() < LOOKUP_TIMEOUT * 2,
            "{:?}",
            started.elapsed()
        );
    }
}
