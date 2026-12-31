//! Lattice issue #2030: the live channel must go through the proxy the other
//! Overleaf requests use. The proxy here is a local stand-in; the choice of
//! proxy is handed in, so no test touches the process's environment.

use super::super::client::{lock, RealtimeClient, RealtimeConfig};
use super::super::mock_server::start_mock;
use super::{dial, system_tls_config};
use crate::runtime as rt;
use hyper_util::client::proxy::matcher::Matcher;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

/// The request heads a fake proxy was sent.
type Seen = Arc<Mutex<Vec<String>>>;

/// A local CONNECT proxy, by its `host:port`. It tunnels to whatever it is
/// asked for, or answers `refusal` and hangs up.
fn fake_proxy(refusal: Option<&'static str>) -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind the fake proxy");
    let address = listener.local_addr().expect("its address").to_string();
    let seen = Seen::default();
    let heads = seen.clone();
    std::thread::spawn(move || {
        for mut client in listener.incoming().map_while(Result::ok) {
            let mut head = Vec::new();
            let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n") && client.read_exact(&mut byte).is_ok() {
                head.push(byte[0]);
            }
            let head = String::from_utf8_lossy(&head).into_owned();
            let target = head.split_whitespace().nth(1).unwrap_or_default().to_string();
            lock(&heads).push(head);
            if let Some(refusal) = refusal {
                let _ = client.write_all(refusal.as_bytes());
                continue;
            }
            let mut server = TcpStream::connect(target).expect("reach the target");
            let _ = client.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n");
            let mut from_server = server.try_clone().expect("a second handle");
            let mut to_client = client.try_clone().expect("a second handle");
            std::thread::spawn(move || std::io::copy(&mut from_server, &mut to_client));
            std::thread::spawn(move || std::io::copy(&mut client, &mut server));
        }
    });
    (address, seen)
}

/// Join a mock project with `proxies` deciding the websocket's route.
fn join(host: &str, proxies: Matcher) {
    let config = RealtimeConfig {
        host: host.to_string(),
        cookie: "overleaf_session2=abc".to_string(),
        project_id: "p1".to_string(),
        user_id: None,
    };
    rt::block_on(RealtimeClient::connect_with(config, proxies, |_| {})).expect("join");
}

#[test]
fn the_live_channel_joins_through_a_connect_tunnel() {
    let (host, _state) = start_mock(false);
    let (proxy, seen) = fake_proxy(None);
    join(&host, Matcher::builder().all(format!("http://{proxy}")).build_lossy());

    let heads = lock(&seen);
    let authority = host.trim_start_matches("http://");
    assert_eq!(heads.len(), 1, "{heads:?}");
    assert!(heads[0].starts_with(&format!("CONNECT {authority} HTTP/1.1\r\n")), "{heads:?}");
}

#[test]
fn an_excluded_host_and_no_proxy_at_all_are_dialed_directly() {
    let (proxy, seen) = fake_proxy(None);
    let excluded = Matcher::builder().all(format!("http://{proxy}")).no("127.0.0.1").build_lossy();
    for proxies in [excluded, Matcher::builder().build_lossy()] {
        let (host, _state) = start_mock(false);
        join(&host, proxies);
    }
    assert!(lock(&seen).is_empty(), "{:?}", lock(&seen));
}

#[test]
fn a_refused_tunnel_names_the_answer_and_not_the_password() {
    let (proxy, seen) = fake_proxy(Some("HTTP/1.1 407 Proxy Authentication Required\r\n\r\n"));
    let proxies = Matcher::builder().https(format!("http://writer:s3cret@{proxy}")).build_lossy();
    let tls = system_tls_config().expect("the system's certificates");

    let error = rt::block_on(dial("https://www.overleaf.com", &proxies, &tls))
        .err()
        .expect("the proxy refused")
        .to_string();

    assert_eq!(error, "through the proxy: it refused the connection (HTTP 407)");
    let heads = lock(&seen);
    assert!(heads[0].starts_with("CONNECT www.overleaf.com:443 HTTP/1.1\r\n"), "{heads:?}");
    // "writer:s3cret" in base64.
    assert!(heads[0].contains("\r\nProxy-Authorization: Basic d3JpdGVyOnMzY3JldA==\r\n"));
}
