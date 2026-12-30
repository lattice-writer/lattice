//! The words of a paragraph: emphasis, links, notes, images and formulas.

use super::config::Piece;
use super::text::{escape, indent, percent_decode};
use super::{has_class, is_heading, math, named, regex, squash, Asset, Converter};
use crate::util::sha256_hex;
use base64::Engine;
use ego_tree::{NodeId, NodeRef};
use scraper::{ElementRef, Node};

/// A note citing a note is written out this far; past it the link stays a link.
const DEEPEST_NOTE: usize = 8;

/// A piece of a paragraph, joined by `assemble` once its neighbours are known.
enum Token {
    /// The page's own words, still to be escaped.
    Text(String),
    Markdown(String),
    /// An emphasis mark around Markdown.
    Wrap(&'static str, String),
    Note(usize),
}

pub(super) fn is_note(element: &ElementRef) -> bool {
    element.value().name() == "d-footnote"
        || has_class(element, &["sidenote", "marginnote", "margin-note"])
}

impl Converter {
    /// `flat` asks for a single line.
    pub(super) fn inline(&self, nodes: &[NodeRef<Node>], flat: bool) -> String {
        let mut tokens = Vec::new();
        for node in nodes {
            self.tokens(*node, &mut tokens);
        }
        let joined = self.assemble(tokens);
        if flat {
            squash(&joined.replace(['\u{1}', '\u{2}'], " ").replace("  \n", " "))
        } else {
            joined
        }
    }

    pub(super) fn inline_children(&self, element: ElementRef, flat: bool) -> String {
        self.inline(&element.children().collect::<Vec<_>>(), flat)
    }

    fn tokens(&self, node: NodeRef<Node>, out: &mut Vec<Token>) {
        if self.dropped.contains(&node.id()) {
            return;
        }
        if let Some(text) = node.value().as_text() {
            out.push(Token::Text(text.replace(['\u{1}', '\u{2}', '\u{3}'], "")));
            return;
        }
        let Some(element) = ElementRef::wrap(node) else {
            return;
        };
        if math::is_math(&element) {
            if !math::is_drawn_beside_source(&element) {
                if let Some(formula) = math::formula(element) {
                    out.push(Token::Markdown(self.tex(&formula.tex, formula.display)));
                }
            }
            return;
        }
        if is_note(&element) {
            let text = indent(&self.blocks(element).join("\n\n"), 4).trim_start().to_string();
            if !text.is_empty() {
                let mut notes = self.notes.borrow_mut();
                notes.push(text);
                out.push(Token::Note(notes.len()));
            }
            return;
        }
        let name = element.value().name();
        let inner = || {
            let mut tokens = Vec::new();
            for child in element.children() {
                self.tokens(child, &mut tokens);
            }
            self.assemble(tokens)
        };
        match name {
            "br" => out.push(Token::Text("\u{2}".into())),
            "strong" | "b" => out.push(Token::Wrap("**", inner())),
            "em" | "i" | "cite" if self.captioning.get() => out.push(Token::Markdown(inner())),
            "em" | "i" | "cite" => out.push(Token::Wrap("*", inner())),
            "del" | "s" => out.push(Token::Wrap("~~", inner())),
            "code" | "kbd" | "tt" | "samp" => out.extend(code_span(element).map(Token::Markdown)),
            "sup" | "sub" => {
                let text = inner();
                if text.trim().is_empty() {
                } else if text.contains("[^") || text.contains("](") {
                    out.push(Token::Markdown(text));
                } else {
                    out.push(Token::Markdown(format!("<{name}>{}</{name}>", text.trim())));
                }
            }
            "d-cite" => {
                let keys = element.attr("key").or_else(|| element.attr("bibtex-key"));
                out.extend(self.cite(keys.unwrap_or("")).map(Token::Markdown));
            }
            "img" => out.extend(self.image(element).map(Token::Markdown)),
            "a" => self.link(element, inner, out),
            "q" => {
                out.push(Token::Text("“".into()));
                out.push(Token::Markdown(inner()));
                out.push(Token::Text("”".into()));
            }
            "svg" | "script" | "style" => {}
            // A summary can stack a label over a title, each its own heading.
            _ if is_heading(&element) => {
                out.push(Token::Text(" ".into()));
                for child in element.children() {
                    self.tokens(child, out);
                }
                out.push(Token::Text(" ".into()));
            }
            _ => {
                for child in element.children() {
                    self.tokens(child, out);
                }
            }
        }
    }

    fn link(&self, a: ElementRef, inner: impl Fn() -> String, out: &mut Vec<Token>) {
        let href = a.attr("href").unwrap_or("");
        let anchor = self.local(href);
        if let Some(id) = &anchor {
            let nested = self.note_depth.get() < DEEPEST_NOTE;
            if let Some(target) = self.note_targets.get(id).filter(|_| nested) {
                out.push(Token::Note(self.note(id, *target, a)));
                return;
            }
        }
        let text = inner();
        if text.trim().is_empty() {
            return;
        }
        let target = match &anchor {
            Some(id) if self.slugs.contains_key(id) => Some(format!("#{}", self.slugs[id])),
            Some(id) if self.linked.contains(id) && is_plain_id(id) => Some(format!("#{id}")),
            _ => self.url(href),
        };
        match target {
            Some(target) if !href.is_empty() && !text.contains('\u{1}') => {
                let lead = if text.starts_with(char::is_whitespace) { " " } else { "" };
                let tail = if text.ends_with(char::is_whitespace) { " " } else { "" };
                out.push(Token::Markdown(format!("{lead}[{}]({target}){tail}", text.trim())));
            }
            _ => out.push(Token::Markdown(text)),
        }
    }

    /// The id a link to this same page points at.
    pub(super) fn local(&self, href: &str) -> Option<String> {
        let url = self.base.join(href).ok()?;
        let fragment = url.fragment().filter(|f| !f.is_empty())?;
        (url.host() == self.base.host() && url.path() == self.base.path())
            .then(|| percent_decode(fragment))
    }

    /// The number of the note defined at `target`, written the first time it
    /// is cited.
    fn note(&self, id: &str, target: NodeId, at: ElementRef) -> usize {
        if let Some(number) = self.note_numbers.borrow().get(id) {
            return *number;
        }
        let number = {
            let mut notes = self.notes.borrow_mut();
            notes.push(String::new());
            notes.len()
        };
        self.note_numbers.borrow_mut().insert(id.to_string(), number);
        let Some(definition) = at.tree().get(target).and_then(ElementRef::wrap) else {
            return number;
        };
        self.note_depth.set(self.note_depth.get() + 1);
        let text = indent(&self.blocks(definition).join("\n\n"), 4);
        self.note_depth.set(self.note_depth.get() - 1);
        let back = regex!(r"\s*\[(?:\\?\[|&#91;)?[↩︎↑^⤴\x{fe0e}\s]+(?:\\?\]|&#93;)?\]\([^)]*\)");
        self.notes.borrow_mut()[number - 1] = back.replace_all(&text, "").trim().to_string();
        number
    }

    /// Joins the pieces. Formulas typed as plain text are found across line
    /// breaks, as the page's own math program finds them.
    fn assemble(&self, tokens: Vec<Token>) -> String {
        let mut parts: Vec<Token> = Vec::new();
        for token in tokens {
            match (parts.last_mut(), token) {
                (Some(Token::Text(last)), Token::Text(next)) => last.push_str(&next),
                (_, token) => parts.push(token),
            }
        }
        let mut out = String::new();
        for (index, part) in parts.iter().enumerate() {
            match part {
                Token::Markdown(markdown) => out.push_str(markdown),
                Token::Note(number) => out.push_str(&format!("[^{number}]")),
                Token::Text(text) => self.words(text, &mut out),
                Token::Wrap(mark, content) => {
                    let next = match parts.get(index + 1) {
                        Some(Token::Text(t) | Token::Markdown(t) | Token::Wrap(_, t)) => {
                            t.chars().next()
                        }
                        _ => None,
                    };
                    wrap(mark, content, next, &mut out);
                }
            }
        }
        out
    }

    fn words(&self, text: &str, out: &mut String) {
        let pieces = self.config.borrow().split(text);
        for piece in pieces {
            match piece {
                Piece::Math(tex, display) => {
                    out.push_str(&self.tex(&tex.replace('\u{2}', " "), display));
                }
                Piece::Words(words) => {
                    let last = out.chars().last();
                    let words = self.hold_references(words, false);
                    let escaped = escape(&words, last);
                    out.push_str(&escaped.replace('\u{2}', "  \n"));
                }
            }
        }
    }

    /// An address safe to write: the web or mail, never a script or data.
    pub(super) fn url(&self, address: &str) -> Option<String> {
        let url = self.base.join(address.trim()).ok()?;
        matches!(url.scheme(), "http" | "https" | "mailto").then(|| {
            url.as_str()
                .replace(' ', "%20")
                .replace('(', "%28")
                .replace(')', "%29")
                .replace('<', "%3C")
                .replace('>', "%3E")
        })
    }

    pub(super) fn image(&self, image: ElementRef) -> Option<String> {
        let alt = squash(image.attr("alt").unwrap_or("")).replace(['[', ']'], "");
        let alt = escape(&alt, None);
        if has_class(&image, &["emoji", "wp-smiley"]) {
            return Some(alt);
        }
        let small =
            image.attr("width").and_then(|w| w.parse::<f32>().ok()).is_some_and(|w| w <= 32.);
        let named_as = format!(
            "{} {}",
            image.attr("src").filter(|s| !s.starts_with("data:")).unwrap_or(""),
            image.attr("class").unwrap_or("")
        );
        if small || regex!(r"(?i)avatar|/icons?/|badge").is_match(&named_as) {
            return None;
        }
        let real = |attribute: &str| {
            image
                .attr(attribute)
                .filter(|s| !s.is_empty() && !s.starts_with("data:") && !s.starts_with("blob:"))
        };
        let lazy = ["data-src", "data-original", "data-lazy-src", "data-actualsrc", "src"];
        let source = lazy.iter().find_map(|a| real(a)).map(str::to_string).or_else(|| {
            image.attr("srcset").or_else(|| image.attr("data-srcset")).and_then(largest)
        });
        if let Some(source) = source {
            let url = self.base.join(&source).ok()?;
            // A resizing proxy names the picture itself in its query.
            let original = url
                .path()
                .ends_with("/_next/image")
                .then(|| url.query_pairs().find(|q| q.0 == "url"))
                .flatten()
                .and_then(|q| self.base.join(&q.1).ok());
            let url = self.url(original.unwrap_or(url).as_str())?;
            return Some(format!("![{alt}]({url})"));
        }
        self.keep(image.attr("src")?).map(|name| format!("![{alt}]({name})"))
    }

    /// Keeps a picture the page carries as data; a short one is a placeholder.
    fn keep(&self, source: &str) -> Option<String> {
        let (kind, data) = source.strip_prefix("data:image/")?.split_once(";base64,")?;
        let (extension, mime) = match kind.to_ascii_lowercase().as_str() {
            "png" => ("png", "image/png"),
            "jpeg" | "jpg" => ("jpg", "image/jpeg"),
            "gif" => ("gif", "image/gif"),
            "webp" => ("webp", "image/webp"),
            _ => return None,
        };
        if data.len() <= 2000 {
            return None;
        }
        let data: String = data.chars().filter(|c| !c.is_ascii_whitespace()).collect();
        let bytes = base64::engine::general_purpose::STANDARD.decode(data).ok()?;
        // Named by its bytes, so a picture kept for an older text is never
        // overwritten by a different one.
        let name = format!("paper_assets/figure-{}.{extension}", &sha256_hex(&bytes)[..16]);
        let mut assets = self.assets.borrow_mut();
        if assets.iter().all(|asset| asset.name != name) {
            assets.push(Asset { name: name.clone(), mime, bytes, source: None });
        }
        Some(name)
    }
}

pub(super) fn is_plain_id(id: &str) -> bool {
    regex!(r"^[\w.:\-]+$").is_match(id)
}

/// The widest picture a `srcset` offers.
fn largest(set: &str) -> Option<String> {
    set.split(", ")
        .flat_map(|part| part.split(",\n"))
        .filter_map(|part| {
            let mut words = part.trim().trim_end_matches(',').split_whitespace();
            let address = words.next()?;
            let width = words.next().and_then(|w| w.trim_end_matches(['w', 'x']).parse().ok());
            (!address.starts_with("data:")).then_some((address, width.unwrap_or(0f32)))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(address, _)| address.to_string())
}

fn code_span(element: ElementRef) -> Option<String> {
    let code = squash(&super::element_text(element));
    if code.is_empty() {
        return None;
    }
    let longest = code.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    let pad = if code.starts_with('`') || code.ends_with('`') { " " } else { "" };
    Some(format!("{fence}{pad}{code}{pad}{fence}"))
}

/// Writes `content` between `mark`s, or as an HTML tag where CommonMark's
/// flanking rules would leave the marks as they are.
fn wrap(mark: &'static str, content: &str, next: Option<char>, out: &mut String) {
    let core = content.trim();
    if core.is_empty() || core.contains('\u{1}') {
        out.push_str(content);
        return;
    }
    if content.starts_with(char::is_whitespace) {
        out.push(' ');
    }
    let spaced = content.ends_with(char::is_whitespace);
    let next = if spaced { Some(' ') } else { next };
    let word = |c: char| c.is_alphanumeric();
    let punctuation = |c: char| !c.is_alphanumeric() && !c.is_whitespace();
    let mut body = core;
    let mut tail = String::new();
    // A closing mark after punctuation and before a word does not close, so
    // the punctuation moves outside it.
    if next.is_some_and(word) {
        while let Some(c) = body
            .chars()
            .last()
            .filter(|c| punctuation(*c) && !matches!(c, ')' | '$' | '`' | '>' | '*' | ']'))
        {
            tail.insert(0, c);
            body = &body[..body.len() - c.len_utf8()];
        }
    }
    let unclosed =
        next.is_some_and(word) && tail.is_empty() && body.chars().last().is_some_and(punctuation);
    let unopened =
        out.chars().last().is_some_and(word) && body.chars().next().is_some_and(punctuation);
    let merged = mark != "~~" && out.ends_with('*');
    if body.is_empty() {
        out.push_str(core);
    } else if unclosed || unopened || merged {
        let tag = match mark {
            "**" => "strong",
            "*" => "em",
            _ => "del",
        };
        out.push_str(&format!("<{tag}>{body}</{tag}>{tail}"));
    } else {
        out.push_str(&format!("{mark}{body}{mark}{tail}"));
    }
    if spaced {
        out.push(' ');
    }
}

/// Whether `element` is walked as words even inside a block.
pub(super) fn is_inline_content(element: &ElementRef) -> bool {
    math::is_math(element) || is_note(element) || named(element, &["d-cite"])
}
