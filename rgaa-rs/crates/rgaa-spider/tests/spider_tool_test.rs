use rgaa_spider::{CrawlSiteArgs, SpiderError, SpiderTool};
use rig_core::tool::PortableTool;

#[tokio::test]
async fn crawl_rejects_private_destinations_before_network_access() {
    let tool = SpiderTool::new();
    let args = CrawlSiteArgs {
        url: "http://127.0.0.1:8080".into(),
        max_pages: Some(1),
        max_depth: Some(0),
        respect_robots_txt: Some(false),
        concurrency_limit: None,
        request_delay_ms: None,
        request_timeout_ms: None,
        crawl_timeout_ms: Some(1_000),
        retry_budget: None,
        url_blacklist: None,
    };

    assert!(matches!(
        tool.call(args).await,
        Err(SpiderError::InvalidUrl(_))
    ));
}
