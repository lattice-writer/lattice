//! Headings, lists, figures and the other blocks of an article.

use super::inline::{is_inline_content, is_plain_id};
use super::text::{indent, paragraphs, summary_html};
use super::{article, code, has_class, is_heading, math, named, regex, Converter};
use ego_tree::{NodeId, NodeRef};
use scraper::{ElementRef, Node};

pub(super) const BLOCK: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "center",
    "d-article",
    "d-appendix",
    "details",
    "dd",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "li",
    "main",
    "ol",
    "p",
    "pre",
    "section",
    "table",
    "ul",
    "video",
    "iframe",
    "noscript",
];

pub(super) fn is_video_address(url: &str) -> bool {
    regex!("youtu|vimeo|bilibili").is_match(url)
}

const CAPTION: &[&str] =
    &["caption", "wp-caption-text", "typecho-caption-text", "image-caption", "figure-caption"];

impl Converter {
    pub(super) fn blocks(&self, parent: ElementRef) -> Vec<String> {
        self.blocks_but(parent, None)
    }

    fn blocks_but(&self, parent: ElementRef, skip: Option<NodeId>) -> Vec<String> {
        let mut out = Vec::new();
        let mut run: Vec<NodeRef<Node>> = Vec::new();
        for child in parent.children() {
            if Some(child.id()) == skip || self.dropped.contains(&child.id()) {
                continue;
            }
            match ElementRef::wrap(child) {
                Some(element)
                    if !is_inline_content(&element)
                        && (named(&element, BLOCK) || self.blocky.contains(&element.id())) =>
                {
                    self.flush(&mut run, &mut out);
                    self.block(element, &mut out);
                }
                _ => run.push(child),
            }
        }
        self.flush(&mut run, &mut out);
        out
    }

    fn flush(&self, run: &mut Vec<NodeRef<Node>>, out: &mut Vec<String>) {
        if !run.is_empty() {
            out.extend(paragraphs(&self.inline(run, false)));
            run.clear();
        }
    }

    fn block(&self, element: ElementRef, out: &mut Vec<String>) {
        if let Some(id) = element.attr("id") {
            if self.linked.contains(id) && !self.slugs.contains_key(id) && is_plain_id(id) {
                out.push(format!("<a id=\"{id}\"></a>"));
            }
        }
        // A formula whose block is a `div` is still one formula.
        if math::is_math(&element) {
            self.flush(&mut vec![*element], out);
            return;
        }
        let name = element.value().name();
        if has_class(&element, CAPTION) && name != "table" {
            out.extend(self.caption(element));
            return;
        }
        match name {
            _ if is_heading(&element) => {
                let text = self.heading_text(&element);
                if !text.is_empty() {
                    let level = name[1..].parse().unwrap_or(2);
                    out.push(format!("{} {text}", "#".repeat(level)));
                }
                // A picture that links to its full size has no words, so
                // the heading's text leaves it out.
                for link in element.descendent_elements().filter(|x| x.value().name() == "a") {
                    if super::element_text(link).trim().is_empty() {
                        for image in link.descendent_elements() {
                            if image.value().name() == "img" && !self.dropped.contains(&image.id())
                            {
                                out.extend(self.image(image));
                            }
                        }
                    }
                }
            }
            "ul" | "ol" => out.extend(Some(self.list(element)).filter(|list| !list.is_empty())),
            "blockquote" => {
                let quoted = self.blocks(element).join("\n\n");
                if !quoted.is_empty() {
                    let lines = quoted.lines().map(|line| match line {
                        "" => ">".to_string(),
                        _ => format!("> {line}"),
                    });
                    out.push(lines.collect::<Vec<_>>().join("\n"));
                }
            }
            "pre" => out.push(code::block(element)),
            "table" => self.table(element, out),
            "figure" => self.figure(element, out),
            "figcaption" => out.extend(self.caption(element)),
            "details" => self.details(element, out),
            "hr" => out.push("---".into()),
            "noscript" => {
                if article::is_script_figure(&element) {
                    let parent = element.parent().and_then(ElementRef::wrap);
                    let id =
                        parent.and_then(|p| p.descendent_elements().find_map(|e| e.attr("id")));
                    out.push(self.interactive(id, None));
                }
            }
            "video" | "iframe" => {
                let source = element
                    .attr("src")
                    .or_else(|| element.child_elements().find_map(|source| source.attr("src")));
                let watched = |url: &str| name == "video" || is_video_address(url);
                if let Some(url) = source.filter(|url| watched(url)).and_then(|url| self.url(url)) {
                    out.push(format!("[Video]({url})"));
                }
            }
            "dt" => {
                let text = self.inline_children(element, true);
                if !text.is_empty() {
                    out.push(format!("**{text}**"));
                }
            }
            "script" | "style" => {}
            _ => out.extend(self.blocks(element)),
        }
    }

    fn details(&self, element: ElementRef, out: &mut Vec<String>) {
        let summary = element.child_elements().find(|c| c.value().name() == "summary");
        let head = summary.map(|s| self.inline_children(s, true)).unwrap_or_default();
        let body = self.blocks_but(element, summary.map(|s| s.id()));
        if body.is_empty() {
            return;
        }
        out.push(format!("<details>\n<summary>{}</summary>", summary_html(&head)));
        out.extend(body);
        out.push("</details>".into());
    }

    pub(super) fn heading_text(&self, heading: &ElementRef) -> String {
        // The link a site adds to every heading so that readers can copy it.
        let is_anchor = |node: &NodeRef<Node>| {
            ElementRef::wrap(*node).is_some_and(|a| {
                a.value().name() == "a"
                    && matches!(
                        super::element_text(a).trim(),
                        "" | "#" | "¶" | "§" | "🔗" | "link" | "Link"
                    )
            })
        };
        let words: Vec<_> = heading.children().filter(|node| !is_anchor(node)).collect();
        let text = self.inline(&words, true);
        // A section number kept in its own element runs into the title.
        regex!(r"^(§?\d+(?:\.\d+)*\.?)([A-Z\p{Han}])").replace(&text, "$1 $2").into_owned()
    }

    fn list(&self, list: ElementRef) -> String {
        let ordered = list.value().name() == "ol";
        let mut number: usize = list.attr("start").and_then(|s| s.parse().ok()).unwrap_or(1);
        let mut items: Vec<String> = Vec::new();
        let mut loose = false;
        for item in list.child_elements() {
            if self.dropped.contains(&item.id()) {
                continue;
            }
            // A list set directly inside a list belongs to the item above.
            if named(&item, &["ul", "ol"]) {
                let nested = self.list(item);
                if let Some(last) = items.last_mut() {
                    let width = if ordered { 3 } else { 2 };
                    last.push_str(&format!("\n{}", indent(&nested, width)));
                }
                continue;
            }
            let mut blocks = self.blocks(item);
            if let Some(id) = item.attr("id") {
                if self.linked.contains(id) && is_plain_id(id) {
                    if let Some(first) = blocks.first_mut() {
                        *first = format!("<a id=\"{id}\"></a>{first}");
                    }
                }
            }
            if blocks.is_empty() {
                continue;
            }
            let marker = if ordered { format!("{number}. ") } else { "- ".to_string() };
            number = number.saturating_add(1);
            let mut body = String::new();
            for (index, block) in blocks.iter().enumerate() {
                if index > 0 {
                    let tight = regex!(r"^(- |\d+\. )").is_match(block);
                    loose |= !tight;
                    body.push_str(if tight { "\n" } else { "\n\n" });
                }
                body.push_str(block);
            }
            items.push(format!("{marker}{}", indent(&body, marker.len()).trim_start()));
        }
        items.join(if loose { "\n\n" } else { "\n" })
    }

    /// A figure its scripts draw: the page is linked in its place.
    fn interactive(&self, id: Option<&str>, figure: Option<ElementRef>) -> String {
        let mut url = self.base.clone();
        url.set_fragment(id);
        let Some(url) = self.url(url.as_str()) else {
            return String::new();
        };
        let nth = figure
            .and_then(|f| self.all_figures.iter().position(|other| *other == f.id()))
            .map(|index| (index, self.all_figures.len()));
        let line = format!("[{}]({url})", super::DRAWN_FIGURE);
        self.drawn.borrow_mut().push(super::DrawnFigure { url, nth });
        line
    }

    fn figure(&self, figure: ElementRef, out: &mut Vec<String>) {
        let count = |names: &[&str]| {
            figure
                .descendent_elements()
                .filter(|e| {
                    named(e, names)
                        && (names.contains(&"img")
                            || !super::ancestors(e).any(|p| p.value().name() == "picture"))
                })
                .count()
        };
        // A chart or a demo of its own page set into this one.
        let framed = count(&["img", "table", "pre"]) == 0
            && figure
                .descendent_elements()
                .filter(|e| e.value().name() == "iframe")
                .any(|e| !e.attr("src").is_some_and(is_video_address));
        // A button beside a listing copies it; beside a table or pictures it
        // drives a demo.
        let scripted = framed
            || count(&["canvas", "input", "select"]) > 0
            || count(&["button"]) > 0 && count(&["pre"]) == 0
            || count(&["svg"]) > 0 && count(&["img", "table", "pre"]) == 0;
        if !scripted {
            out.extend(self.blocks(figure));
            return;
        }
        let says = |e: &ElementRef| {
            e.value().name() == "figcaption"
                || e.value().classes().any(|c| c.to_lowercase().ends_with("caption"))
                || article::is_lead(e)
        };
        let mut captions: Vec<ElementRef> = Vec::new();
        for element in figure.descendent_elements().filter(|e| says(e) && !self.gone(e)) {
            if !captions.iter().any(|c| element.ancestors().any(|a| a.id() == c.id())) {
                captions.push(element);
            }
        }
        out.push(self.interactive(figure.attr("id"), Some(figure)));
        for caption in captions {
            out.extend(self.caption(caption));
        }
    }

    /// A caption is one italic run, so italics inside it are left plain.
    pub(super) fn caption(&self, caption: ElementRef) -> Vec<String> {
        let before = self.captioning.replace(true);
        let blocks = self.blocks(caption);
        self.captioning.set(before);
        blocks
            .into_iter()
            .map(|block| {
                let own_block =
                    ["$$", "- ", "![", "<", "|", "```", "*"].iter().any(|s| block.starts_with(s));
                if own_block {
                    block
                } else {
                    format!("*{block}*")
                }
            })
            .collect()
    }
}
