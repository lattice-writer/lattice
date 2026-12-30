//! What the walk needs to know before it starts.

use super::tex::{rows, takes_number};
use super::text::{slug, strip_markup};
use super::{ancestors, element_text, has_class, is_heading, named, regex, Converter};
use scraper::{ElementRef, Html};
use std::collections::HashMap;

impl Converter {
    pub(super) fn gone(&self, element: &ElementRef) -> bool {
        self.dropped.contains(&element.id())
            || element.ancestors().any(|a| self.dropped.contains(&a.id()))
    }

    /// Where notes are defined, which anchors are linked to, each heading's
    /// slug and the numbers the page's math program gave its equations.
    pub(super) fn prepare(&mut self, document: &Html, roots: &[ElementRef]) {
        let mut ids = HashMap::new();
        for element in document.root_element().descendent_elements() {
            if let Some(id) = element.attr("id") {
                ids.entry(id.to_string()).or_insert(element);
            }
        }
        for root in roots {
            let links: Vec<ElementRef> = root
                .descendent_elements()
                .filter(|a| a.value().name() == "a" && !self.gone(a))
                .collect();
            for link in links {
                let Some(id) = link.attr("href").and_then(|href| self.local(href)) else {
                    continue;
                };
                let Some(target) = ids.get(&id) else {
                    continue;
                };
                let listed = ancestors(target).take(4).any(|a| {
                    has_class(&a, &["footnotes", "footnote", "footnotes-list", "endnotes"])
                        || a.attr("role") == Some("doc-endnotes")
                        || a.attr("data-footnotes").is_some()
                        || a.attr("id") == Some("footnotes")
                }) || regex!(r"^(fn|footnote|user-content-fn)[-:_]?\d*").is_match(&id);
                let mark = element_text(link);
                let mark = mark.trim().trim_matches(['[', ']', '(', ')']);
                let is_note = listed
                    && named(target, &["li", "p", "div"])
                    && mark.len() <= 4
                    && !mark.contains(['↩', '^']);
                if is_note {
                    self.note_targets.insert(id, target.id());
                } else {
                    self.linked.insert(id);
                }
            }
        }
        self.name_headings(roots);
        self.number_labels(roots);
        // Naming the headings walked their words, which counted anything
        // cited in them.
        self.notes.borrow_mut().clear();
        self.note_numbers.borrow_mut().clear();
        self.citations.borrow_mut().clear();
        self.assets.borrow_mut().clear();
        self.equation.set(0);
    }

    fn name_headings(&mut self, roots: &[ElementRef]) {
        let mut used: HashMap<String, usize> = HashMap::new();
        for root in roots {
            let headings: Vec<ElementRef> =
                root.descendent_elements().filter(|h| is_heading(h) && !self.gone(h)).collect();
            for heading in headings {
                let name = slug(&strip_markup(&self.heading_text(&heading)));
                let count = used.entry(name.clone()).or_insert(0);
                let name = if *count == 0 { name } else { format!("{name}-{count}") };
                *count += 1;
                // The id a link uses may be on the heading, inside it, or on
                // a section the heading opens.
                let section = heading
                    .parent()
                    .and_then(ElementRef::wrap)
                    .filter(|p| p.child_elements().next().is_some_and(|c| c.id() == heading.id()))
                    .and_then(|p| p.attr("id"));
                let inner = heading.descendent_elements().filter_map(|e| e.attr("id"));
                for id in heading.attr("id").into_iter().chain(inner).chain(section) {
                    self.slugs.insert(id.to_string(), name.clone());
                }
            }
        }
    }

    fn number_labels(&mut self, roots: &[ElementRef]) {
        if !self.config.borrow().numbered {
            return;
        }
        let environment = regex!(r"\\begin\{(equation|align|gather)\}");
        let label = regex!(r"\\label\{([^}]+)\}");
        let mut number = 0;
        for root in roots {
            let text = element_text(*root);
            for found in environment.captures_iter(&text) {
                let opened = found.get(0).map_or(0, |m| m.end());
                // An inner `matrix` or `cases` closes before its environment does.
                let close = format!("\\end{{{}}}", &found[1]);
                let Some(length) = text[opened..].find(&close) else {
                    continue;
                };
                for row in rows(&found[1], &text[opened..opened + length]) {
                    if !takes_number(row) {
                        continue;
                    }
                    number += 1;
                    if let Some(name) = label.captures(row) {
                        self.labels.insert(name[1].to_string(), number);
                    }
                }
            }
        }
    }

    /// Notes are written where they are cited, so the list of them goes.
    pub(super) fn drop_note_lists(&mut self, document: &Html) {
        for target in self.note_targets.values() {
            let Some(node) = document.tree.get(*target) else {
                continue;
            };
            self.dropped.insert(*target);
            let list = node.ancestors().filter_map(ElementRef::wrap).take(3).find(|a| {
                has_class(a, &["footnotes", "endnotes"])
                    || a.attr("role") == Some("doc-endnotes")
                    || a.attr("data-footnotes").is_some()
            });
            if let Some(list) = list {
                self.dropped.insert(list.id());
            }
        }
    }
}
