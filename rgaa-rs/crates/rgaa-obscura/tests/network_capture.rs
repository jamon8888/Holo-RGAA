use futures_util::{SinkExt, StreamExt};
use rgaa_obscura::ObscuraBridge;
use std::{
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
use tokio::{
    net::TcpStream,
    time::{timeout, Instant},
};
use tokio_tungstenite::{connect_async, tungstenite::Message, MaybeTlsStream, WebSocketStream};

static E2E_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static CACHE_HITS: AtomicUsize = AtomicUsize::new(0);

type BrowserSocket = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn command(
    ws: &mut BrowserSocket,
    id: &mut u64,
    session: Option<&str>,
    method: &str,
    params: serde_json::Value,
) -> serde_json::Value {
    *id += 1;
    let command_id = *id;
    let mut message = serde_json::json!({"id": command_id, "method": method, "params": params});
    if let Some(session) = session {
        message["sessionId"] = session.into();
    }
    ws.send(Message::Text(message.to_string()))
        .await
        .expect("send CDP command");
    loop {
        let Message::Text(text) = ws.next().await.expect("CDP response").expect("CDP frame") else {
            continue;
        };
        let response: serde_json::Value = serde_json::from_str(&text).expect("CDP JSON");
        if response.get("id").and_then(|value| value.as_u64()) == Some(command_id) {
            return response["result"].clone();
        }
    }
}

async fn navigate_and_count_cache_events(
    ws: &mut BrowserSocket,
    id: &mut u64,
    session: &str,
    url: &str,
) -> (usize, usize) {
    *id += 1;
    ws.send(Message::Text(
        serde_json::json!({"id":*id,"sessionId":session,"method":"Page.navigate","params":{"url":url}})
            .to_string(),
    ))
    .await
    .expect("send navigation");
    let mut loaded = false;
    let mut quiet_until = None;
    let mut cache_events = 0;
    let mut cached_responses = 0;
    let deadline = Instant::now() + std::time::Duration::from_secs(10);
    loop {
        assert!(Instant::now() < deadline, "local cache page load timed out");
        if loaded && quiet_until.is_some_and(|until| Instant::now() >= until) {
            break;
        }
        let wait = quiet_until
            .map(|until| {
                until
                    .saturating_duration_since(Instant::now())
                    .min(std::time::Duration::from_millis(500))
            })
            .unwrap_or(std::time::Duration::from_secs(1));
        let Ok(Some(Ok(Message::Text(text)))) = timeout(wait, ws.next()).await else {
            continue;
        };
        let event: serde_json::Value = serde_json::from_str(&text).expect("CDP event JSON");
        match event.get("method").and_then(|value| value.as_str()) {
            Some("Network.requestServedFromCache") => cache_events += 1,
            Some("Network.responseReceived")
                if event
                    .pointer("/params/response/fromDiskCache")
                    .and_then(|value| value.as_bool())
                    == Some(true) =>
            {
                cached_responses += 1
            }
            Some("Page.loadEventFired") => loaded = true,
            _ => {}
        }
        if loaded {
            quiet_until = Some(Instant::now() + std::time::Duration::from_millis(500));
        }
    }
    (cache_events, cached_responses)
}

fn serve() -> (u16, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("0.0.0.0:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut buf = [0; 2048];
            let n = stream.read(&mut buf).unwrap_or(0);
            let request_path = String::from_utf8_lossy(&buf[..n])
                .split_whitespace()
                .nth(1)
                .unwrap_or("/")
                .to_owned();
            let path = request_path.trim_start_matches('/');
            if path == "redirect-host" {
                let response = format!("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.2:{port}/network-capture-redirected.html\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                let _ = stream.write_all(response.as_bytes());
                continue;
            }
            if path == "slow-page" {
                std::thread::sleep(std::time::Duration::from_secs(31));
            }
            let file = if path.is_empty() || path == "slow-page" {
                "network-capture.html"
            } else {
                path
            };
            if file == "network-capture-cache.svg" {
                CACHE_HITS.fetch_add(1, Ordering::Relaxed);
            }
            let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../rgaa-test-corpus/fixtures")
                .join(file);
            let body = std::fs::read(path).unwrap_or_default();
            let mime = match file.rsplit('.').next().unwrap_or("") {
                "css" => "text/css",
                "js" => "text/javascript",
                "svg" => "image/svg+xml",
                "json" => "application/json",
                _ => "text/html",
            };
            let cache =
                if file == "network-capture-cache.html" || file == "network-capture-cache.svg" {
                    "public, max-age=3600"
                } else {
                    "no-store"
                };
            let set_cookie = if file == "network-capture-cookies.html" {
                "Set-Cookie: par_entete=secret-entete; Path=/; HttpOnly\r\n"
            } else {
                ""
            };
            let head = format!("HTTP/1.1 200 OK\r\n{set_cookie}Content-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: {cache}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream
                .write_all(head.as_bytes())
                .and_then(|_| stream.write_all(&body));
        }
    });
    (port, task)
}

#[tokio::test]
async fn corpus_network_capture_is_deduplicated_and_filters_denied_hosts() {
    if !rgaa_test_corpus::e2e::enabled("network_capture") {
        return;
    }
    let _guard = E2E_LOCK.lock().await;
    rgaa_test_corpus::e2e::allow_private_network();
    let (port, _server) = serve();
    let mut bridge = ObscuraBridge::new()
        .with_ephemeral_port()
        .expect("port CDP éphémère");
    bridge.start_server().await.expect("serveur Obscura");
    let url = format!("http://127.0.0.1:{port}/");
    let allowed = |host: &str| host == "127.0.0.1";
    let first = bridge
        .capture_network(&url, Some(&allowed))
        .await
        .expect("capture réseau");
    let second = bridge
        .capture_network(&url, Some(&allowed))
        .await
        .expect("seconde capture");
    let mut first_summary = first.clone();
    let mut second_summary = second.clone();
    for request in first_summary.iter_mut().chain(&mut second_summary) {
        request.id.clear();
    }
    assert_eq!(first_summary, second_summary, "la liste des requêtes doit être stable; les identifiants de document sont générés par le navigateur");
    assert_eq!(
        first.len(),
        5,
        "document, CSS, JS, image et fetch attendus: {first:#?}"
    );
    assert_eq!(
        first
            .iter()
            .map(|r| &r.id)
            .collect::<std::collections::HashSet<_>>()
            .len(),
        first.len(),
        "requestId dédupliqués"
    );
    assert!(first
        .iter()
        .all(|r| r.status == Some(200) && !r.third_party));
    assert!(first.iter().all(|r| r.transferred_bytes.is_none()));
    assert!(first.iter().all(|r| r.decoded_bytes.is_some()));
    assert!(first
        .iter()
        .all(|r| r.response_headers.contains_key("content-type")));
    assert!(bridge
        .capture_network(&url, None)
        .await
        .expect("capture sans garde")
        .is_empty());
    let analysis = bridge
        .capture_analysis_page(&url)
        .await
        .expect("capture d'analyse");
    assert_eq!(analysis.network.requests.len(), 5);
    assert!(analysis
        .network
        .requests
        .iter()
        .all(|request| request.transferred_bytes.is_none() && request.decoded_bytes.is_some()));
}

#[tokio::test]
async fn denied_subrequest_is_not_in_network_journal() {
    if !rgaa_test_corpus::e2e::enabled("network_capture_denied_host") {
        return;
    }
    let _guard = E2E_LOCK.lock().await;
    rgaa_test_corpus::e2e::allow_private_network();
    let (port, _server) = serve();
    let mut bridge = ObscuraBridge::new()
        .with_ephemeral_port()
        .expect("port CDP éphémère");
    bridge.start_server().await.expect("serveur Obscura");
    let url = format!("http://127.0.0.1:{port}/");
    let allowed = |host: &str| host == "127.0.0.1";
    let requests = bridge
        .capture_network(&url, Some(&allowed))
        .await
        .expect("capture réseau");
    assert!(requests
        .iter()
        .all(|request| !request.url.contains("127.0.0.2:9")));
    assert!(requests.iter().all(|r| reqwest::Url::parse(&r.url)
        .ok()
        .and_then(|u| u.host_str().map(&allowed))
        .unwrap_or(false)));
    assert!(bridge
        .capture_network("http://127.0.0.2:9/", Some(&allowed))
        .await
        .expect("navigation refusée par le prédicat")
        .is_empty());
}

#[tokio::test]
async fn third_party_uses_final_document_host_after_local_redirect() {
    if !rgaa_test_corpus::e2e::enabled("network_capture_redirect") {
        return;
    }
    let _guard = E2E_LOCK.lock().await;
    rgaa_test_corpus::e2e::allow_private_network();
    let (port, _server) = serve();
    let mut bridge = ObscuraBridge::new()
        .with_ephemeral_port()
        .expect("port CDP éphémère");
    bridge.start_server().await.expect("serveur Obscura");
    let allowed = |host: &str| host == "127.0.0.1" || host == "127.0.0.2";
    let requests = bridge
        .capture_network(
            &format!("http://127.0.0.1:{port}/redirect-host"),
            Some(&allowed),
        )
        .await
        .expect("capture après redirection locale");
    let document = requests
        .iter()
        .find(|request| request.resource_type.as_deref() == Some("Document"))
        .expect("requête Document finale");
    assert!(
        document.url.contains("127.0.0.2"),
        "URL finale: {}",
        document.url
    );
    assert!(!document.third_party);
    assert!(requests
        .iter()
        .filter(|request| request.url.contains("127.0.0.2"))
        .all(|request| !request.third_party));
}

#[tokio::test]
async fn slow_request_is_waited_for_and_deadline_keeps_pending_entry() {
    if !rgaa_test_corpus::e2e::enabled("network_capture_slow") {
        return;
    }
    let _guard = E2E_LOCK.lock().await;
    rgaa_test_corpus::e2e::allow_private_network();
    let (port, _server) = serve();
    let mut bridge = ObscuraBridge::new()
        .with_ephemeral_port()
        .expect("port CDP éphémère");
    bridge.start_server().await.expect("serveur Obscura");
    let allowed = |host: &str| host == "127.0.0.1";
    let capture = bridge
        .capture_network(
            &format!("http://127.0.0.1:{port}/slow-page"),
            Some(&allowed),
        )
        .await;
    let requests = capture.expect("la capture retourne son journal à l'échéance");
    let slow = requests
        .iter()
        .find(|request| request.url.ends_with("/slow-page"))
        .unwrap_or_else(|| panic!("la requête en attente reste dans le journal: {requests:#?}"));
    assert_eq!(slow.status, None, "requête en attente à l'échéance");
}

#[tokio::test]
async fn measure_request_served_from_cache_event_under_obscura_024() {
    if !rgaa_test_corpus::e2e::enabled("network_capture_cache_event") {
        return;
    }
    let _guard = E2E_LOCK.lock().await;
    rgaa_test_corpus::e2e::allow_private_network();
    let (port, _server) = serve();
    CACHE_HITS.store(0, Ordering::Relaxed);
    let mut bridge = ObscuraBridge::new()
        .with_ephemeral_port()
        .expect("port CDP éphémère");
    bridge.start_server().await.expect("serveur Obscura");
    let version = reqwest::get(format!(
        "http://127.0.0.1:{}/json/version",
        bridge.server_port()
    ))
    .await
    .expect("version CDP")
    .json::<serde_json::Value>()
    .await
    .expect("JSON version CDP");
    let ws_url = version["webSocketDebuggerUrl"]
        .as_str()
        .expect("URL WebSocket CDP");
    let (mut ws, _) = connect_async(ws_url).await.expect("WebSocket CDP");
    let mut id = 0;
    let target = command(
        &mut ws,
        &mut id,
        None,
        "Target.createTarget",
        serde_json::json!({"url":"about:blank"}),
    )
    .await;
    let target_id = target["targetId"].as_str().expect("targetId");
    let attached = command(
        &mut ws,
        &mut id,
        None,
        "Target.attachToTarget",
        serde_json::json!({"targetId":target_id,"flatten":true}),
    )
    .await;
    let session = attached["sessionId"]
        .as_str()
        .expect("sessionId")
        .to_owned();
    command(
        &mut ws,
        &mut id,
        Some(&session),
        "Page.enable",
        serde_json::json!({}),
    )
    .await;
    command(
        &mut ws,
        &mut id,
        Some(&session),
        "Network.enable",
        serde_json::json!({}),
    )
    .await;
    command(
        &mut ws,
        &mut id,
        Some(&session),
        "Network.setCacheDisabled",
        serde_json::json!({"cacheDisabled":false}),
    )
    .await;
    let url = format!("http://127.0.0.1:{port}/network-capture-cache.html");
    let first = navigate_and_count_cache_events(&mut ws, &mut id, &session, &url).await;
    let first_hits = CACHE_HITS.load(Ordering::Relaxed);
    let second = navigate_and_count_cache_events(&mut ws, &mut id, &session, &url).await;
    let second_hits = CACHE_HITS.load(Ordering::Relaxed);
    let cache_events = first.0 + second.0;
    let cached_responses = first.1 + second.1;
    println!("Network.requestServedFromCache events: {cache_events}; responses marked fromDiskCache: {cached_responses}");
    assert!(
        second_hits > 0,
        "la réponse locale cacheable doit être servie au moins une fois"
    );
    assert_eq!(
        first_hits, second_hits,
        "la navigation répétée doit réutiliser les réponses cacheables"
    );
    assert_eq!(
        cache_events, 0,
        "Obscura 0.2.4 cache event measurement changed"
    );
    command(
        &mut ws,
        &mut id,
        None,
        "Target.closeTarget",
        serde_json::json!({"targetId":target_id}),
    )
    .await;
}

#[tokio::test]
async fn cookies_are_captured_without_values_and_do_not_leak_between_captures() {
    if !rgaa_test_corpus::e2e::enabled("network_capture_cookies") {
        return;
    }
    let _guard = E2E_LOCK.lock().await;
    rgaa_test_corpus::e2e::allow_private_network();
    let (port, _server) = serve();
    let mut bridge = ObscuraBridge::new()
        .with_ephemeral_port()
        .expect("port CDP éphémère");
    bridge.start_server().await.expect("serveur Obscura");
    let allowed = |host: &str| host == "127.0.0.1";
    let capture = bridge
        .capture_network_with_cookies(
            &format!("http://127.0.0.1:{port}/network-capture-cookies.html"),
            Some(&allowed),
        )
        .await
        .expect("capture avec cookies");
    let cookies = capture.cookies.expect("Obscura expose ses cookies");
    assert_eq!(
        cookies.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
        ["par_entete", "par_script"],
        "cookies attendus: {cookies:#?}"
    );
    assert!(!format!("{cookies:?}").contains("secret-"));

    let next = bridge
        .capture_network_with_cookies(&format!("http://127.0.0.1:{port}/"), Some(&allowed))
        .await
        .expect("capture suivante");
    assert_eq!(
        next.cookies,
        Some(Vec::new()),
        "contexte neuf à chaque capture"
    );
}
