//! A server-rendered React page as its scripts would leave it.
//!
//! React streams a page in the order its data arrives: the late parts, often
//! the whole article (LessWrong, Alignment Forum), sit in hidden elements at
//! the end, with a `$RC` or `$RS` call naming the placeholder each belongs in.

use super::{element_text, regex};
use ego_tree::NodeId;
use scraper::{Html, Node};
use std::collections::HashMap;

pub(super) fn settle(document: &mut Html) {
    let mut ids: HashMap<String, NodeId> = HashMap::new();
    let mut calls = Vec::new();
    for element in document.root_element().descendent_elements() {
        if let Some(id) = element.attr("id").filter(|id| regex!(r"^[BSP]:[0-9a-f]+$").is_match(id))
        {
            ids.entry(id.to_string()).or_insert(element.id());
        }
        if element.value().name() == "script" {
            let script = element_text(element);
            for call in regex!(r#"\$R([CS])\("([BSP]:[0-9a-f]+)","([BSP]:[0-9a-f]+)""#)
                .captures_iter(&script)
            {
                calls.push((call[1] == *"C", call[2].to_string(), call[3].to_string()));
            }
        }
    }
    for (boundary, first, second) in calls {
        // `$RC` names the boundary then its content, `$RS` the other way.
        let (place, content) = if boundary { (&first, &second) } else { (&second, &first) };
        let (Some(&place), Some(&content)) = (ids.get(place), ids.get(content)) else {
            continue;
        };
        let into_itself = document.tree.get(place).is_none_or(|place| {
            place.id() == content || place.ancestors().any(|a| a.id() == content)
        });
        if into_itself {
            continue;
        }
        let children: Vec<NodeId> = match document.tree.get(content) {
            Some(content) => content.children().map(|c| c.id()).collect(),
            None => continue,
        };
        // A boundary shows its fallback until the comment that closes it.
        let fallback = if boundary { fallback(document, place) } else { Vec::new() };
        for child in children {
            if let Some(mut place) = document.tree.get_mut(place) {
                place.insert_id_before(child);
            }
        }
        for id in fallback.into_iter().chain([place]) {
            if let Some(mut node) = document.tree.get_mut(id) {
                node.detach();
            }
        }
    }
}

fn fallback(document: &Html, template: NodeId) -> Vec<NodeId> {
    let mut nodes = Vec::new();
    let mut depth = 0;
    let mut next = document.tree.get(template).and_then(|t| t.next_sibling());
    while let Some(node) = next {
        if let Node::Comment(comment) = node.value() {
            match &**comment {
                "/$" if depth == 0 => return nodes,
                "/$" => depth -= 1,
                "$" | "$?" | "$!" => depth += 1,
                _ => {}
            }
        }
        nodes.push(node.id());
        next = node.next_sibling();
    }
    // No end in sight: better to keep the fallback than drop the page's rest.
    Vec::new()
}
