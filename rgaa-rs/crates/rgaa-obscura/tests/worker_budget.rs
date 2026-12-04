use std::time::Duration;

use rgaa_obscura::ObscuraBridge;
use tokio::net::TcpStream;

#[tokio::test]
async fn second_bridge_starts_and_timed_out_bridge_releases_its_process_and_lease() {
    if !rgaa_test_corpus::e2e::enabled("worker_budget") {
        return;
    }

    std::env::set_var("OBSCURA_WORKERS", "12");

    let mut first = ObscuraBridge::from_env()
        .with_ephemeral_port()
        .expect("first ephemeral CDP port");
    first.start_server().await.expect("first bridge starts");
    let first_port = first.server_port();

    let mut second = ObscuraBridge::from_env()
        .with_ephemeral_port()
        .expect("second ephemeral CDP port");
    let second_port = second.server_port();
    second
        .start_server()
        .await
        .expect("second bridge starts while first runs");

    assert!(TcpStream::connect(("127.0.0.1", first_port)).await.is_ok());
    assert!(TcpStream::connect(("127.0.0.1", second_port)).await.is_ok());

    let timeout = tokio::time::timeout(Duration::from_millis(50), async move {
        let _second = second;
        std::future::pending::<()>().await;
    })
    .await;
    assert!(timeout.is_err(), "the audit future should hit its deadline");

    tokio::time::sleep(Duration::from_millis(250)).await;
    assert!(TcpStream::connect(("127.0.0.1", second_port))
        .await
        .is_err());
    assert!(TcpStream::connect(("127.0.0.1", first_port)).await.is_ok());

    let mut replacement = ObscuraBridge::from_env()
        .with_ephemeral_port()
        .expect("replacement ephemeral CDP port");
    replacement
        .start_server()
        .await
        .expect("timed-out bridge releases its worker lease");

    drop(replacement);
    drop(first);
}
