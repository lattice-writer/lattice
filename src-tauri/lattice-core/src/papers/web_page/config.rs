//! What a page's own configuration says about math typed as plain text, and
//! the macros it defines.

use super::{element_text, regex};
use scraper::Html;
use std::collections::{HashMap, HashSet};

/// No inline formula typed between single dollars is longer than this.
const LONGEST_DOLLAR_FORMULA: usize = 2000;

/// A page's macros may refer to each other; expansion stops here, so a macro
/// that names itself cannot grow without end.
const LONGEST_EXPANSION: usize = 20_000;

#[derive(Default)]
pub(super) struct Config {
    /// The page runs a program that draws typed math.
    on: bool,
    /// Single dollars delimit math.
    dollar: bool,
    /// Display environments are numbered.
    pub(super) numbered: bool,
    /// Every display formula is, `tags: 'all'`.
    pub(super) every: bool,
    /// Name to argument count and body.
    macros: HashMap<String, (usize, String)>,
}

/// The `{…}` group at the start of `text`, braces included.
pub(super) fn balanced(text: &str) -> Option<&str> {
    let mut depth = 0;
    let mut escaped = false;
    for (index, c) in text.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&text[..=index]);
                }
            }
            _ => {}
        }
    }
    None
}

/// A piece of typed text: words, or a formula between the page's delimiters.
pub(super) enum Piece<'a> {
    Words(&'a str),
    Math(String, bool),
}

impl Config {
    pub(super) fn read(document: &Html) -> Self {
        let mut config = Config::default();
        let scripts = document
            .root_element()
            .descendent_elements()
            .filter(|e| matches!(e.value().name(), "script" | "d-front-matter"));
        for script in scripts {
            if script.attr("type").is_some_and(|t| t.starts_with("math/")) {
                continue;
            }
            let source = script.attr("src").unwrap_or("").to_lowercase();
            let text = element_text(script);
            if ["mathjax", "auto-render", "distill"].iter().any(|name| source.contains(name))
                // cnblogs turns its loader on with `cb_enable_mathjax`.
                || text.to_ascii_lowercase().contains("mathjax")
                || text.contains("renderMathInElement")
            {
                config.on = true;
            }
            if !["MathJax", "renderMathInElement", "delimiters", "inlineMath"]
                .iter()
                .any(|name| text.contains(name))
            {
                continue;
            }
            if text.contains("'$'") || text.contains("\"$\"") {
                config.dollar = true;
            }
            let tags = regex!(r#"(?:tags|autoNumber)\s*:\s*\[?\s*["'](ams|AMS|all)["']"#);
            if let Some(found) = tags.captures(&text) {
                config.numbered = true;
                config.every |= &found[1] == "all";
            }
            config.read_macros(&text);
        }
        config
    }

    /// The `macros: {…}` block of a MathJax or KaTeX setup.
    fn read_macros(&mut self, script: &str) {
        let Some(start) = regex!(r"(?:macros|Macros)\s*:\s*\{").find(script) else { return };
        let Some(body) = balanced(&script[start.end() - 1..]) else { return };
        let entry = regex!(
            r#"["']?\\{0,2}(\w+)["']?\s*:\s*(?:\[\s*)?["']((?:\\.|[^"'\\])*)["']\s*(?:,\s*(\d))?"#
        );
        for found in entry.captures_iter(body) {
            let arguments = found.get(3).map_or(0, |n| n.as_str().parse().unwrap_or(0));
            self.macros.insert(found[1].to_string(), (arguments, found[2].replace("\\\\", "\\")));
        }
    }

    /// Take the `\newcommand` lines out of `tex` and remember them: a page's
    /// own definitions work for every formula after them.
    pub(super) fn learn(&mut self, tex: &str) -> String {
        let definition = regex!(
            r"\\(?:re)?newcommand\*?\s*\{?\\(\w+)\}?\s*(?:\[(\d)\])?\s*\{|\\def\s*\\(\w+)((?:#\d)*)\s*\{|\\DeclareMathOperator(\*?)\s*\{\\(\w+)\}\s*\{"
        );
        let mut out = String::new();
        let mut at = 0;
        while let Some(found) = definition.captures(&tex[at..]) {
            let whole = found.get(0).unwrap();
            let Some(body) = balanced(&tex[at + whole.end() - 1..]) else { break };
            out.push_str(&tex[at..at + whole.start()]);
            let inner = body[1..body.len() - 1].to_string();
            if let Some(name) = found.get(1) {
                let arguments = found.get(2).map_or(0, |n| n.as_str().parse().unwrap_or(0));
                self.macros.insert(name.as_str().into(), (arguments, inner));
            } else if let Some(name) = found.get(3) {
                let arguments = found.get(4).map_or(0, |a| a.as_str().len() / 2);
                self.macros.insert(name.as_str().into(), (arguments, inner));
            } else if let Some(name) = found.get(6) {
                let star = found.get(5).map_or("", |s| s.as_str());
                let operator = format!("\\operatorname{star}{{{inner}}}");
                self.macros.insert(name.as_str().into(), (0, operator));
            }
            at += whole.end() - 1 + body.len();
        }
        out.push_str(&tex[at..]);
        out
    }

    /// `tex` with the page's own macros written out.
    pub(super) fn expand(&self, tex: &str) -> String {
        if self.macros.is_empty() {
            return tex.to_string();
        }
        let mut current = tex.to_string();
        for _ in 0..4 {
            let Some(next) = self.expand_once(&current) else { break };
            current = next;
        }
        current
    }

    /// One pass; `None` when nothing was a macro or the result grew too long.
    fn expand_once(&self, tex: &str) -> Option<String> {
        let command = regex!(r"\\([A-Za-z]+)");
        let mut out = String::new();
        let mut at = 0;
        let mut hit = false;
        while let Some(found) = command.captures(&tex[at..]) {
            let whole = found.get(0).unwrap();
            out.push_str(&tex[at..at + whole.start()]);
            let mut end = at + whole.end();
            match self.macros.get(&found[1]) {
                Some((arguments, body)) => {
                    hit = true;
                    let mut body = body.clone();
                    for index in 1..=*arguments {
                        let rest = &tex[end..];
                        let space = rest.len() - rest.trim_start().len();
                        let argument = match rest[space..].chars().next() {
                            Some('{') => balanced(&rest[space..]).unwrap_or("{}"),
                            Some(c) => &rest[space..space + c.len_utf8()],
                            None => "",
                        };
                        end += space + argument.len();
                        let bare = argument
                            .strip_prefix('{')
                            .and_then(|a| a.strip_suffix('}'))
                            .unwrap_or(argument);
                        body = body.replace(&format!("#{index}"), bare);
                        if body.len() > LONGEST_EXPANSION {
                            return None;
                        }
                    }
                    let swallows = tex[end..].starts_with(|c: char| c.is_ascii_alphabetic())
                        && body.ends_with(|c: char| c.is_ascii_alphabetic());
                    out.push_str(&body);
                    if swallows {
                        out.push(' ');
                    }
                }
                None => out.push_str(whole.as_str()),
            }
            at = end;
            if out.len() > LONGEST_EXPANSION {
                return None;
            }
        }
        out.push_str(&tex[at..]);
        hit.then_some(out)
    }

    /// `text` cut into words and the formulas typed into it.
    pub(super) fn split<'a>(&self, text: &'a str) -> Vec<Piece<'a>> {
        if !self.on {
            return vec![Piece::Words(text)];
        }
        let bytes = text.as_bytes();
        let mut out = Vec::new();
        let (mut from, mut i) = (0, 0);
        // Closing delimiters already searched for to the end and not found.
        let mut absent = HashSet::new();
        while i < bytes.len() {
            let rest = &text[i..];
            if rest.starts_with("\\$") {
                i += 2;
                continue;
            }
            match self.formula_at(rest, &mut absent) {
                Some((start, end, length, display)) => {
                    if i > from {
                        out.push(Piece::Words(&text[from..i]));
                    }
                    out.push(Piece::Math(rest[start..end].trim().to_string(), display));
                    i += length;
                    from = i;
                }
                None => i += rest.chars().next().map_or(1, char::len_utf8),
            }
        }
        if from < text.len() {
            out.push(Piece::Words(&text[from..]));
        }
        out
    }

    /// The formula `rest` opens with: where its TeX starts and ends, its
    /// whole length, and whether it is set on its own line.
    fn formula_at(
        &self, rest: &str, absent: &mut HashSet<String>,
    ) -> Option<(usize, usize, usize, bool)> {
        let mut closing = |text: &str, close: &str| {
            if absent.contains(close) {
                return None;
            }
            let found = text.find(close);
            if found.is_none() {
                absent.insert(close.to_string());
            }
            found
        };
        if let Some(inner) = rest.strip_prefix("$$") {
            return closing(inner, "$$").map(|end| (2, 2 + end, 4 + end, true));
        }
        if rest.starts_with("\\[") {
            return closing(rest, "\\]").map(|end| (2, end, end + 2, true));
        }
        if rest.starts_with("\\(") {
            return closing(rest, "\\)").map(|end| (2, end, end + 2, false));
        }
        if let Some(inner) = rest.strip_prefix("\\begin{") {
            let name = &inner[..inner.find('}')?];
            let is_name = name.len() < 16
                && name.trim_end_matches('*').chars().all(|c| c.is_ascii_alphabetic());
            if !is_name {
                return None;
            }
            let close = format!("\\end{{{name}}}");
            let end = closing(rest, &close)? + close.len();
            return Some((0, end, end, true));
        }
        if self.dollar && rest.starts_with('$') {
            let bytes = rest.as_bytes();
            let (mut j, mut depth) = (1, 0);
            while j < bytes.len().min(LONGEST_DOLLAR_FORMULA) {
                match bytes[j] {
                    b'\\' => j += 1,
                    b'{' => depth += 1,
                    b'}' => depth -= 1,
                    b'$' if depth <= 0 => break,
                    _ => {}
                }
                j += 1;
            }
            if j > 1 && bytes.get(j) == Some(&b'$') {
                return Some((1, j, j + 1, false));
            }
        }
        None
    }
}
