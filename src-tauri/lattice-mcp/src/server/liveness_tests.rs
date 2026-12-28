//! LATT-959: a connection whose program is gone is dropped by itself, an idle
//! one that answers is not, and nor is one that never answers pings.
//!
//! A bounded check of [`Pulse`], which decides all of it: every order of the
//! five things that can happen to a connection, up to [`DEPTH`] of them, with
//! the expected beat worked out from the history alone.

use super::liveness::{Beat, Pulse, UNANSWERED_LIMIT, answers_ping, ping};

/// Long enough for an answer, the limit's pings and a drop, with two events to
/// spare in any order.
const DEPTH: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    Line,
    Answer,
    Begins,
    Ends,
    Sweep,
}

/// What a sweep after `history` does, by the rules as they are written.
fn expected(history: &[Event]) -> Beat {
    let busy = history.iter().rev().find(|event| matches!(event, Event::Begins | Event::Ends));
    if busy == Some(&Event::Begins) {
        return Beat::Wait;
    }
    if !history.contains(&Event::Answer) {
        // Never answered: one ping, ever.
        return if asked(history) { Beat::Wait } else { Beat::Ping };
    }
    let unanswered = history.iter().rev().take_while(|event| **event == Event::Sweep).count();
    // A ping sent before the first answer is not one of the six.
    if unanswered >= 6 { Beat::Drop } else { Beat::Ping }
}

/// Whether some sweep before the end found the connection idle.
fn asked(history: &[Event]) -> bool {
    let mut busy = false;
    history.iter().any(|event| {
        match event {
            Event::Begins => busy = true,
            Event::Ends => busy = false,
            _ => {}
        }
        *event == Event::Sweep && !busy
    })
}

fn walk(pulse: Pulse, history: &mut Vec<Event>, sweeps: &mut [u64; 3]) {
    if history.len() == DEPTH {
        return;
    }
    for event in [Event::Line, Event::Answer, Event::Begins, Event::Ends, Event::Sweep] {
        let mut next = pulse.clone();
        match event {
            Event::Line => next.heard(false),
            Event::Answer => next.heard(true),
            Event::Begins => next.busy(true),
            Event::Ends => next.busy(false),
            Event::Sweep => {
                let beat = next.sweep();
                assert_eq!(beat, expected(history), "after {history:?}");
                sweeps[match beat {
                    Beat::Ping => 0,
                    Beat::Drop => 1,
                    Beat::Wait => 2,
                }] += 1;
            }
        }
        history.push(event);
        walk(next, history, sweeps);
        history.pop();
    }
}

#[test]
fn only_a_connection_that_answered_and_then_stopped_is_dropped() {
    assert_eq!(UNANSWERED_LIMIT, 6, "the oracle above counts to six");
    let mut sweeps = [0; 3];
    walk(Pulse::default(), &mut Vec::new(), &mut sweeps);
    assert!(sweeps.iter().all(|seen| *seen > 0), "every beat was reached: {sweeps:?}");
}

#[test]
fn an_error_answers_a_ping_and_a_request_does_not() {
    let id = ping(3)["id"].clone();
    let error = serde_json::json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601 } });
    assert!(answers_ping(&error));
    assert!(!answers_ping(&ping(3)));
    assert!(!answers_ping(&serde_json::json!({ "jsonrpc": "2.0", "id": 7, "result": {} })));
}
