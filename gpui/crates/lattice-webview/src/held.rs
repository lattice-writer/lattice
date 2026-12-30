//! What an island holds for its page until the page listens.

use crate::bridge::Outbound;

/// Hold `message` until the page listens: every response and every request of
/// the composer in order, and of each other event only the latest, in the
/// place of the first, since a page that has not loaded needs only where
/// things stand (an island never shown would otherwise gather an event per
/// change on disk). A composer request is something the writer asked for, so
/// none replaces another.
pub(crate) fn hold(queue: &mut Vec<Outbound>, message: Outbound) {
    let held = match &message {
        Outbound::Event { kind, .. } if kind != "agent:deck-request" => queue.iter_mut().find(
            |held| matches!(held, Outbound::Event { kind: held_kind, .. } if held_kind == kind),
        ),
        _ => None,
    };
    match held {
        Some(held) => *held = message,
        None => queue.push(message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn a_page_not_yet_listening_gets_the_latest_of_each_event_and_every_response() {
        let mut queue = Vec::new();
        for revision in 0..100 {
            hold(
                &mut queue,
                Outbound::event("html:assets-changed", Value::Null),
            );
            hold(
                &mut queue,
                Outbound::event("html:render", json!({ "revision": revision })),
            );
        }
        hold(&mut queue, Outbound::response(1, Ok(json!("a"))));
        hold(&mut queue, Outbound::response(2, Err("b".into())));
        hold(
            &mut queue,
            Outbound::event("html:assets-changed", Value::Null),
        );
        assert_eq!(
            queue,
            vec![
                Outbound::event("html:assets-changed", Value::Null),
                Outbound::event("html:render", json!({ "revision": 99 })),
                Outbound::response(1, Ok(json!("a"))),
                Outbound::response(2, Err("b".into())),
            ]
        );
    }

    // The captain's ask: notes saved before the Agent's page listens are not
    // lost ("消息排队，不丢"), so one composer request never replaces another.
    #[test]
    fn a_page_not_yet_listening_gets_every_composer_request() {
        let ask = |number: u32| {
            Outbound::event(
                "agent:deck-request",
                json!({ "kind": "revise-annotations", "annotations": [number] }),
            )
        };
        let mut queue = Vec::new();
        hold(&mut queue, ask(1));
        hold(&mut queue, ask(2));
        assert_eq!(queue, vec![ask(1), ask(2)]);
    }
}
