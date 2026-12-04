use rgaa_obscura::ObscuraBridge;
use std::{
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
};

static E2E_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn serve() -> (u16, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut buf = [0; 2048];
            let n = stream.read(&mut buf).unwrap_or(0);
            let path = String::from_utf8_lossy(&buf[..n])
                .split_whitespace()
                .nth(1)
                .unwrap_or("/")
                .trim_start_matches('/')
                .to_owned();
            let file = if path.is_empty() {
                "network-capture.html"
            } else {
                &path
            };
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
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len());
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
    assert!(
        first.iter().all(|r| r.decoded_bytes.is_none()),
        "Obscura 0.2.4 ne fournit pas de taille décodée dans les événements mesurés"
    );
    assert!(first
        .iter()
        .all(|r| r.response_headers.contains_key("content-type")));
    assert!(bridge
        .capture_network(&url, None)
        .await
        .expect("capture sans garde")
        .is_empty());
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
