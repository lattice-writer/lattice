//! LATT-959, over the real socket: who is pinged, who is dropped, and what a
//! dropped connection is told. A sweep is called by hand, as the app's timer
//! calls it. Unix only: a Windows pipe is never swept.

use std::sync::{Arc, mpsc};

use serde_json::{Value, json};

use super::{
    liveness::{DROPPED, UNANSWERED_LIMIT},
    tests::{Client, Running, echo, quiet},
    *,
};

/// A client that relays pings, past `notifications/initialized`, and the
/// first ping it got.
fn joined(host: &Running) -> (Client, Value) {
    let mut client = host.client();
    client.send(&json!({ "lattice": "hello", "token": host.token, "pings": true }));
    assert_eq!(client.value()["lattice"], "ready");
    client.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    // The echo answers the notification too, before the host's ping.
    let _ = client.value();
    let ping = client.value();
    assert_eq!(ping["method"], "ping", "{ping}");
    (client, ping)
}

impl Client {
    fn pong(&mut self, ping: &Value) {
        self.send(&json!({ "jsonrpc": "2.0", "id": ping["id"], "result": {} }));
    }

    /// A round trip, after which the host has read every line sent before it.
    fn settle(&mut self) {
        assert_eq!(self.ping(1)["id"], 1);
    }
}

#[test]
fn a_client_that_stops_answering_is_told_and_dropped() {
    let (left, gone) = mpsc::channel();
    let host = Running::start(
        Arc::new(echo),
        Arc::new(move |presence| {
            if let Presence::Left(id) = presence {
                let _ = left.send(id);
            }
        }),
    );
    let (mut client, ping) = joined(&host);
    client.pong(&ping);
    client.settle();
    for sweep in 1..=UNANSWERED_LIMIT {
        assert!(host.stopper.sweep().is_empty(), "sweep {sweep}");
        assert_eq!(client.value()["method"], "ping");
    }
    assert_eq!(host.stopper.sweep(), vec![1]);
    assert_eq!(client.value()["method"], DROPPED);
    assert_eq!(client.line(), None, "the connection ends");
    assert_eq!(gone.recv_timeout(std::time::Duration::from_secs(10)), Ok(1));
    host.stop();
}

#[test]
fn an_idle_client_that_answers_and_one_that_never_does_both_stay() {
    let host = Running::start(Arc::new(echo), quiet());
    let (mut answers, first) = joined(&host);
    let (mut ignores, _) = joined(&host);
    answers.pong(&first);
    answers.settle();
    for _ in 0..3 * UNANSWERED_LIMIT {
        assert!(host.stopper.sweep().is_empty());
        let ping = answers.value();
        answers.pong(&ping);
        answers.settle();
    }
    // The silent one got no ping but the first: its own request's answer is
    // the next line.
    ignores.settle();
    host.stop();
}

#[test]
fn a_client_that_cannot_relay_pings_gets_none() {
    let host = Running::start(Arc::new(echo), quiet());
    let mut client = host.client();
    assert_eq!(client.hello(&host.token)["lattice"], "ready");
    client.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    let _ = client.value();
    assert!(host.stopper.sweep().is_empty());
    client.settle();
    assert_eq!(host.stopper.caller(1), Some(Caller::default()));
    host.stop();
}

#[test]
fn a_client_waiting_on_a_call_is_not_dropped() {
    let (entered, entering) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let released = std::sync::Mutex::new(released);
    let host = Running::start(
        Arc::new(move |client, message| {
            if message["method"] == "wait" {
                let _ = entered.send(());
                let _ = released.lock().unwrap().recv();
            }
            echo(client, message)
        }),
        quiet(),
    );
    let (mut client, ping) = joined(&host);
    client.pong(&ping);
    client.send(&json!({ "jsonrpc": "2.0", "id": 9, "method": "wait" }));
    entering.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    for _ in 0..3 * UNANSWERED_LIMIT {
        assert!(host.stopper.sweep().is_empty());
    }
    release.send(()).unwrap();
    assert_eq!(client.value()["id"], 9, "no ping was sent while it waited");
    host.stop();
}

#[test]
fn the_hello_says_where_the_client_came_from() {
    let host = Running::start(Arc::new(echo), quiet());
    let mut client = host.client();
    let hello = json!({
        "lattice": "hello", "token": host.token, "pings": true, "from": "100.64.0.7",
    });
    client.send(&hello);
    assert_eq!(client.value()["lattice"], "ready");
    client.settle();
    let caller = host.stopper.caller(1).unwrap();
    assert_eq!(caller.from, Some("100.64.0.7".parse().unwrap()));
    host.stop();
}
