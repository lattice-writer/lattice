//! What a tracked change's card in the visual editor asks of the app, over
//! `md:overleaf-accept` and `md:overleaf-reject`.

use super::MarkdownEvent;

/// A card's Accept or Reject: the writer's own tracked changes are named
/// `local:<version>:<index>,…`, everything else is Overleaf's suggestion.
pub(super) fn suggestion_decided(id: String, accept: bool) -> MarkdownEvent {
    let local = id.strip_prefix("local:").and_then(|rest| {
        let (version, indices) = rest.split_once(':')?;
        let indices = indices.split(',').map(|index| index.parse().ok());
        Some((
            version.parse().ok()?,
            indices.collect::<Option<Vec<usize>>>()?,
        ))
    });
    match local {
        Some((version, indices)) => MarkdownEvent::ReviewChanges {
            version,
            indices,
            accept,
        },
        None if accept => MarkdownEvent::OverleafAccept(id),
        None => MarkdownEvent::OverleafReject(id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ask: local ids must not be taken for Overleaf's, both kinds of
    /// card arriving on one channel.
    #[test]
    fn a_cards_answer_goes_to_whose_change_it_names() {
        assert!(matches!(
            suggestion_decided("local:3:0,2".into(), false),
            MarkdownEvent::ReviewChanges { version: 3, indices, accept: false } if indices == [0, 2]
        ));
        assert!(matches!(
            suggestion_decided("ol-3:1".into(), true),
            MarkdownEvent::OverleafAccept(id) if id == "ol-3:1"
        ));
    }
}
