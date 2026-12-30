//! Code listings, without the line numbers and buttons drawn around them.

use super::{ancestors, element_text, has_class, named, regex};
use ego_tree::NodeRef;
use scraper::{ElementRef, Node};

fn is_furniture(element: &ElementRef) -> bool {
    has_class(
        element,
        &[
            "gutter",
            "lineno",
            "linenos",
            "line-number",
            "line-numbers-rows",
            "ln",
            "copy-button",
            "code-lang",
            // mdBook hides these lines until the reader asks for them.
            "boring",
            // Juejin's bar over a listing: its language and a copy link.
            "code-block-extension-header",
        ],
    ) || named(element, &["button", "style", "script"])
}

fn text(node: NodeRef<Node>, out: &mut String) {
    if let Some(words) = node.value().as_text() {
        out.push_str(words);
        return;
    }
    let Some(element) = ElementRef::wrap(node) else {
        return;
    };
    if is_furniture(&element) {
        return;
    }
    if element.value().name() == "br" {
        out.push('\n');
        return;
    }
    // Some highlighters write one element per line with no line break between.
    let line = named(&element, &["div", "li", "tr", "p"])
        || has_class(&element, &["line", "view-line", "token-line"])
            && element.next_siblings().find_map(ElementRef::wrap).is_some()
            && !element
                .next_sibling()
                .is_some_and(|s| s.value().as_text().is_some_and(|t| t.contains('\n')))
            && !element_text(element).ends_with('\n');
    for child in element.children() {
        text(child, out);
    }
    if line && (!out.ends_with('\n') || element_text(element).is_empty()) {
        out.push('\n');
    }
}

pub(super) fn block(listing: ElementRef) -> String {
    let mut code = String::new();
    for child in listing.children() {
        text(child, &mut code);
    }
    let code = code.trim_end().trim_start_matches('\n');
    let language = std::iter::once(listing)
        .chain(listing.descendent_elements().filter(|e| e.value().name() == "code").take(1))
        .chain(ancestors(&listing).take(3))
        .find_map(|e| {
            let attribute = e.attr("data-lang").or_else(|| e.attr("data-language"));
            let class = e.value().classes().find_map(|class| {
                ["language-", "lang-", "highlight-source-"]
                    .iter()
                    .find_map(|prefix| class.strip_prefix(prefix))
            });
            attribute.or(class)
        })
        .filter(|l| !["plaintext", "text", "none", "plain"].contains(l))
        .filter(|l| regex!(r"^[\w+#.\-]+$").is_match(l))
        .unwrap_or_default();
    let longest = code
        .lines()
        .map(|line| line.trim_start().bytes().take_while(|b| *b == b'`').count())
        .max()
        .unwrap_or(0);
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence}{language}\n{code}\n{fence}")
}
