use crate::egress::{public_http_url, PublicResolver};
use crate::error::SpiderError;
use crate::types::{CrawlSiteArgs, CrawlSiteOutput, CrawlStats, PageSummary};
use rig_core::tool::PortableTool;
use serde::{Deserialize, Serialize};
use spider::configuration::RedirectPolicy;
use spider::website::Website;
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;

// Keep the complete HTML needed by the raw-vs-rendered comparison (F-MES-4).
const HTML_TRUNCATE_LEN: usize = 256 * 1024;
/// Broadcast channel capacity for `Website::subscribe` — increased to handle
/// faster producers without lagging. Use larger buffer for concurrent crawls.
const SUBSCRIBE_CAPACITY: usize = 64;
/// A crawl with no caller-supplied budget still needs one: an unbounded
/// crawl can hold the tool (and the agent waiting on it) forever.
const DEFAULT_CRAWL_TIMEOUT: Duration = Duration::from_secs(60);
/// Slack above the crawl's own budget for the outer guard, which also
/// covers a single connect that ignores the internal timeout.
const OUTER_TIMEOUT_SLACK: Duration = Duration::from_secs(5);

/// Stops the spawned crawl if the calling future is dropped before it completes.
struct AbortCrawlOnDrop(tokio::task::AbortHandle);

impl Drop for AbortCrawlOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Truncates at the last UTF-8 character boundary at or before `max`, never
/// in the middle of a multi-byte character. The second field reports whether
/// anything was cut off.
fn truncate_utf8(input: &str, max: usize) -> (&str, bool) {
    if input.len() <= max {
        return (input, false);
    }
    let mut end = max;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    (&input[..end], true)
}

fn crawl_budget(args: &CrawlSiteArgs) -> Duration {
    args.crawl_timeout_ms
        .map(Duration::from_millis)
        .unwrap_or(DEFAULT_CRAWL_TIMEOUT)
}

/// True when `url` matches any blacklist pattern (plain substring match).
fn is_blacklisted(url: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|pat| url.contains(pat.as_str()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpiderTool;

impl SpiderTool {
    pub const fn new() -> Self {
        Self
    }
}

impl Default for SpiderTool {
    fn default() -> Self {
        Self::new()
    }
}

impl PortableTool for SpiderTool {
    const NAME: &'static str = "crawl_site";
    type Error = SpiderError;
    type Args = CrawlSiteArgs;
    type Output = CrawlSiteOutput;

    fn description(&self) -> String {
        "Crawl a website and discover pages for RGAA accessibility auditing. \
         Returns raw HTML and links for each discovered page so the LLM can \
         determine which pages are RGAA-relevant (mandatory pages, forms, \
         navigation, etc.)."
            .to_string()
    }

    fn parameters(&self) -> serde_json::Value {
        serde_json::to_value(schemars::schema_for!(CrawlSiteArgs)).expect("valid schema")
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let start = std::time::Instant::now();
        let max_pages = args.max_pages.unwrap_or(20);
        let max_depth = args.max_depth.unwrap_or(3);
        let respect_robots = args.respect_robots_txt.unwrap_or(true);
        let crawl_timeout = crawl_budget(&args);

        if !public_http_url(&args.url) {
            return Err(SpiderError::InvalidUrl(args.url));
        }

        let mut website = Website::new(&args.url);
        website
            .with_depth(max_depth as usize)
            .with_limit(max_pages)
            .with_respect_robots_txt(respect_robots)
            .with_user_agent(Some("RGAA-Audit-Bot/1.0"))
            .with_redirect_policy(RedirectPolicy::Strict);

        let client = website
            .configure_http_client_builder()
            .no_proxy()
            .dns_resolver(PublicResolver)
            .build()
            .map_err(|error| SpiderError::PageFetchFailed(error.to_string()))?;
        website.set_http_client(client);

        if let Some(limit) = args.concurrency_limit {
            website.with_concurrency_limit(Some(limit));
        }
        if let Some(delay) = args.request_delay_ms {
            website.with_delay(delay);
        }
        if let Some(timeout_ms) = args.request_timeout_ms {
            website.with_request_timeout(Some(Duration::from_millis(timeout_ms)));
        }
        // Always set a budget — the default when the caller supplies none.
        website.with_crawl_timeout(Some(crawl_timeout));
        if let Some(retry) = args.retry_budget {
            website.with_retry(retry);
        }
        // Filtered on receipt below rather than via `Website::with_blacklist_url`,
        // which takes the crawler's own `CompactString` type — a version-pinned
        // transitive dep not worth taking on directly for a substring filter.
        let url_blacklist = args.url_blacklist.clone().unwrap_or_default();

        // Stream page summaries as they're crawled instead of buffering the
        // whole crawl: subscribe before starting, then drain the broadcast
        // channel concurrently with the crawl task. `total_discovered` counts
        // every page the crawler saw; `pages` is capped at `max_pages`.
        let mut rx = website.subscribe(SUBSCRIBE_CAPACITY);
        let crawl_handle = tokio::spawn(async move {
            let crawl_started = std::time::Instant::now();
            website.crawl().await;
            let timed_out = crawl_started.elapsed() >= crawl_timeout;
            let blocked_by_robots = website.get_extra_links().len();
            // Drop `website` (and its broadcast sender) here, at the end of
            // the task's own execution, rather than returning it: the sender
            // must go away as soon as the crawl finishes so `drain`'s
            // `rx.recv()` observes the channel close promptly. Returning
            // `website` instead would keep it (and the sender) alive inside
            // the still-unpolled JoinHandle result, deadlocking `drain`.
            drop(website);
            (blocked_by_robots, timed_out)
        });
        // The outer audit timeout may drop this call before the crawl's own
        // deadline. Never detach the spawned crawl when that happens.
        let _abort_crawl_on_drop = AbortCrawlOnDrop(crawl_handle.abort_handle());

        let mut pages = Vec::with_capacity(max_pages as usize);
        let mut total_discovered: usize = 0;
        let drain = async {
            loop {
                match rx.recv().await {
                    Ok(page) => {
                        // Count every page the crawler actually produced,
                        // before the blacklist filters it out — a blacklist
                        // match means "don't keep it", not "the crawler
                        // never saw it".
                        total_discovered += 1;
                        let url = page.get_url().to_string();
                        if is_blacklisted(&url, &url_blacklist) {
                            continue;
                        }
                        if pages.len() < max_pages as usize {
                            let raw_html = page.get_html();
                            let (html, truncated) =
                                truncate_utf8(raw_html.as_ref(), HTML_TRUNCATE_LEN);
                            let html = html.to_string();
                            pages.push(PageSummary {
                                url,
                                html,
                                links: Vec::new(),
                                status_code: page.status_code.as_u16(),
                                truncated,
                            });
                        }
                    }
                    // Channel closes once the crawl finishes and drops its sender.
                    Err(RecvError::Closed) => break,
                    // We fell behind the broadcast buffer — keep draining
                    // rather than treating a slow consumer as a crawl
                    // failure, but still count the pages we missed so
                    // total_discovered doesn't understate them.
                    Err(RecvError::Lagged(skipped)) => {
                        total_discovered += skipped as usize;
                        continue;
                    }
                }
            }
        };

        // Belt-and-suspenders: `with_crawl_timeout` makes the crawl itself
        // stop at the budget, but an outer timeout guarantees this call never
        // hangs the caller even if that internal timeout is bypassed (e.g. a
        // single pathological connect that ignores it).
        let outer_budget = crawl_timeout + OUTER_TIMEOUT_SLACK;
        let (timed_out, blocked_count) =
            match tokio::time::timeout(outer_budget, futures::future::join(drain, crawl_handle))
                .await
            {
                Ok((_, Ok((blocked_by_robots, timed_out)))) => (timed_out, blocked_by_robots),
                Ok((_, Err(_join_err))) => (false, 0),
                Err(_elapsed) => {
                    // Outer guard fired: the internal crawl_timeout didn't stop
                    // the crawl on its own. Returning drops the abort guard so
                    // the crawl cannot outlive this call or hold a worker.
                    (true, 0)
                }
            };

        let duration_ms = start.elapsed().as_millis() as u64;

        let crawl_stats = CrawlStats {
            pages_crawled: pages.len(),
            duration_ms,
            blocked_by_robots: blocked_count,
            timed_out,
        };

        Ok(CrawlSiteOutput {
            pages,
            total_discovered,
            crawl_stats,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blacklist_matches_substring() {
        let patterns = vec!["/admin".to_string(), "logout".to_string()];
        assert!(is_blacklisted("https://example.com/admin/users", &patterns));
        assert!(is_blacklisted("https://example.com/user/logout", &patterns));
    }

    #[test]
    fn blacklist_rejects_non_matching_url() {
        let patterns = vec!["/admin".to_string()];
        assert!(!is_blacklisted("https://example.com/home", &patterns));
    }

    #[test]
    fn empty_blacklist_matches_nothing() {
        assert!(!is_blacklisted("https://example.com/admin", &[]));
    }

    #[test]
    fn truncation_never_splits_a_multibyte_character() {
        // One 2-byte character per code point: cutting at an arbitrary byte
        // would land inside a character and panic on slicing.
        let input = "é".repeat(10);
        let (short, truncated) = truncate_utf8(&input, 5);
        assert!(truncated);
        assert_eq!(short, "é".repeat(2));
        assert!(short.len() <= 5);
        assert!(std::str::from_utf8(short.as_bytes()).is_ok());
    }

    #[test]
    fn truncation_leaves_short_input_untouched() {
        let input = "café";
        let (kept, truncated) = truncate_utf8(input, HTML_TRUNCATE_LEN);
        assert_eq!(kept, input);
        assert!(!truncated);
    }

    #[test]
    fn two_hundred_kilobyte_page_is_kept_for_raw_vs_rendered_comparison() {
        let input = "a".repeat(200 * 1024);
        let (kept, truncated) = truncate_utf8(&input, HTML_TRUNCATE_LEN);
        assert_eq!(kept.len(), input.len());
        assert!(!truncated);
    }

    #[test]
    fn a_missing_crawl_budget_uses_the_default_and_an_explicit_one_wins() {
        let args = CrawlSiteArgs {
            url: "https://example.test".to_string(),
            max_pages: None,
            max_depth: None,
            respect_robots_txt: None,
            concurrency_limit: None,
            request_delay_ms: None,
            request_timeout_ms: None,
            crawl_timeout_ms: None,
            retry_budget: None,
            url_blacklist: None,
        };
        assert_eq!(crawl_budget(&args), DEFAULT_CRAWL_TIMEOUT);
        let args = CrawlSiteArgs {
            crawl_timeout_ms: Some(1_234),
            ..args
        };
        assert_eq!(crawl_budget(&args), Duration::from_millis(1_234));
    }

    #[tokio::test]
    async fn dropping_the_call_future_aborts_the_crawl_task() {
        let started = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let crawl_started = std::sync::Arc::clone(&started);
        let crawl_handle = tokio::spawn(async move {
            crawl_started.store(true, std::sync::atomic::Ordering::Release);
            std::future::pending::<()>().await;
        });
        while !started.load(std::sync::atomic::Ordering::Acquire) {
            tokio::task::yield_now().await;
        }

        {
            let abort_on_drop = AbortCrawlOnDrop(crawl_handle.abort_handle());
            let call_future = async move {
                let _abort_on_drop = abort_on_drop;
                std::future::pending::<()>().await;
            };
            tokio::pin!(call_future);
            tokio::select! {
                biased;
                () = &mut call_future => panic!("call future should remain pending"),
                () = tokio::task::yield_now() => (),
            }
        }
        assert!(crawl_handle.await.unwrap_err().is_cancelled());
    }
}
