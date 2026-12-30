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

/// MkDocs Material ties a listing to the list after it by `(1)!` in its
/// comments, which the page draws as a button and leaves out of what it
/// copies. With one note there is nothing to tell apart, so the mark and a
/// comment holding only it go; with several, their numbers stay.
fn unmarked(listing: ElementRef, code: &str) -> String {
    let holder = listing
        .parent()
        .and_then(ElementRef::wrap)
        .filter(|parent| has_class(parent, &["highlight"]))
        .unwrap_or(listing);
    let notes = holder
        .next_siblings()
        .find_map(ElementRef::wrap)
        .filter(|next| next.value().name() == "ol")
        .map(|list| list.child_elements().filter(|e| e.value().name() == "li").count());
    match notes {
        None => code.to_string(),
        Some(0 | 1) => {
            let alone = regex!(
                r"(?m)[ \t]*(?://|#|/\*|<!--|--|;)[ \t]*\(\d+\)!(?:[ \t]*(?:\*/|-->))?[ \t]*$"
            );
            let stripped = alone.replace_all(code, "");
            let stripped = regex!(r"(?m)[ \t]*\(\d+\)!").replace_all(&stripped, "");
            // A listing that is all mark would be left empty.
            match stripped.trim().is_empty() {
                true => numbered(code),
                false => stripped.into_owned(),
            }
        }
        Some(_) => numbered(code),
    }
}

fn numbered(code: &str) -> String {
    regex!(r"\((\d+)\)!").replace_all(code, "($1)").into_owned()
}

pub(super) fn block(listing: ElementRef) -> String {
    let mut code = String::new();
    for child in listing.children() {
        text(child, &mut code);
    }
    let code = unmarked(listing, &code);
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
