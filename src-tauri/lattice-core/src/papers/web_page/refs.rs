//! Distill-style citations: keys in the text, records in a bibliography.

use super::config::balanced;
use super::text::escape;
use super::{element_text, regex, squash, Converter};
use scraper::{ElementRef, Html};
use std::collections::HashMap;

type Record = HashMap<String, String>;

#[derive(Default)]
pub(super) struct Bibliography {
    records: HashMap<String, Record>,
}

impl Bibliography {
    /// From the bibliography file the page names, and from the records the
    /// page carries in itself, which take precedence.
    pub(super) fn read(document: &Html, file: Option<&str>) -> Self {
        let mut bibliography = Bibliography::default();
        if let Some(file) = file {
            bibliography.bibtex(file);
        }
        let scripts = document
            .root_element()
            .descendent_elements()
            .filter(|e| e.value().name() == "d-bibliography")
            .flat_map(|e| e.descendent_elements().filter(|s| s.value().name() == "script"));
        for script in scripts {
            bibliography.script(script);
        }
        bibliography
    }

    fn script(&mut self, script: ElementRef) {
        let text = element_text(script);
        let Ok(serde_json::Value::Array(entries)) = serde_json::from_str(&text) else {
            self.bibtex(&text);
            return;
        };
        for entry in entries {
            if let (Some(key), Some(fields)) = (entry[0].as_str(), entry[1].as_object()) {
                let fields = fields
                    .iter()
                    .filter_map(|(name, v)| Some((name.to_lowercase(), v.as_str()?.to_string())))
                    .collect();
                self.records.insert(key.to_string(), fields);
            }
        }
    }

    fn bibtex(&mut self, text: &str) {
        let entry = regex!(r"@(\w+)\s*\{\s*([^,\s]+)\s*,");
        let field = regex!(r"(\w+)\s*=\s*");
        for found in entry.captures_iter(text) {
            let whole = found.get(0).map_or(0..0, |m| m.range());
            let Some(open) = text[whole.clone()].find('{').map(|at| whole.start + at) else {
                continue;
            };
            let Some(body) = balanced(&text[open..]) else {
                continue;
            };
            let Some(rest) = body.get(whole.end - open..body.len() - 1) else {
                continue;
            };
            let mut fields = Record::new();
            let mut at = 0;
            while let Some(name) = field.captures(&rest[at..]) {
                let start = at + name.get(0).map_or(0, |m| m.end());
                let value = &rest[start..];
                let value = match value.chars().next() {
                    Some('{') => match balanced(value) {
                        Some(braced) => braced,
                        None => break,
                    },
                    Some('"') => match value[1..].find('"') {
                        Some(end) => &value[..end + 2],
                        None => break,
                    },
                    _ => &value[..value.find([',', '\n']).unwrap_or(value.len())],
                };
                let words = clean(value.trim_matches(['{', '}', '"']));
                fields.insert(name[1].to_lowercase(), squash(&words));
                at = start + value.len();
            }
            self.records.insert(found[2].to_string(), fields);
        }
    }
}

/// BibTeX's escapes and accents as the characters they stand for.
fn clean(value: &str) -> String {
    let value = value.replace("\\&", "&").replace("\\_", "_").replace("\\%", "%");
    let accent = regex!(r#"\\(['`^"~=.uvHck])\s*\{?\\?([A-Za-z])\}?"#);
    let value = value.replace("--", "–");
    let value = accent.replace_all(&value, |found: &regex::Captures| {
        let mark = match &found[1] {
            "'" => '\u{301}',
            "`" => '\u{300}',
            "^" => '\u{302}',
            "\"" => '\u{308}',
            "~" => '\u{303}',
            "=" => '\u{304}',
            "." => '\u{307}',
            "u" => '\u{306}',
            "v" => '\u{30c}',
            "H" => '\u{30b}',
            "c" => '\u{327}',
            _ => '\u{328}',
        };
        format!("{}{mark}", &found[2])
    });
    value.replace(['{', '}'], "")
}

fn authors(list: &str) -> String {
    let names: Vec<String> = list
        .split(" and ")
        .map(|name| match name.split_once(',') {
            Some((last, first)) => format!("{} {}", first.trim(), last.trim()),
            None => name.trim().to_string(),
        })
        .collect();
    match names.as_slice() {
        [] | [_] | [_, _] => names.join(" and "),
        [first, ..] if names.len() > 6 => format!("{first} et al."),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

impl Converter {
    /// Numbered links to the reference list, in the order first cited.
    pub(super) fn cite(&self, keys: &str) -> Option<String> {
        let mut order = self.citations.borrow_mut();
        let links: Vec<String> = keys
            .split(',')
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .map(|key| {
                let at = order.iter().position(|k| k == key).unwrap_or_else(|| {
                    order.push(key.to_string());
                    order.len() - 1
                });
                format!("[{0}](#ref-{0})", at + 1)
            })
            .collect();
        (!links.is_empty()).then(|| format!("[{}]", links.join(", ")))
    }

    pub(super) fn references(&self) -> Vec<String> {
        let order = self.citations.borrow();
        if order.is_empty() {
            return Vec::new();
        }
        let line = |(index, key): (usize, &String)| {
            let record = self.bibliography.records.get(key);
            let field = |name: &str| record.and_then(|r| r.get(name)).filter(|v| !v.is_empty());
            let link = field("url")
                .cloned()
                .or_else(|| {
                    field("doi").map(|d| match d.starts_with("http") {
                        true => d.clone(),
                        false => format!("https://doi.org/{d}"),
                    })
                })
                .or_else(|| field("eprint").map(|e| format!("https://arxiv.org/abs/{e}")))
                .and_then(|link| self.url(&link));
            let title = escape(field("title").unwrap_or(key), None);
            let title = match link {
                Some(link) => format!("[{title}]({link})"),
                None => title,
            };
            let venue = field("journal").or_else(|| field("booktitle"));
            let parts = [
                field("author").map(|a| escape(&authors(a), None)),
                Some(title),
                venue.map(|v| format!("*{}*", escape(v, None))),
                field("year").map(|y| escape(y, None)),
            ];
            let text = parts.into_iter().flatten().collect::<Vec<_>>().join(". ");
            let number = index + 1;
            format!("{number}. <a id=\"ref-{number}\"></a>{}.", text.replace("..", "."))
        };
        let list = order.iter().enumerate().map(line).collect::<Vec<_>>().join("\n");
        vec!["## References".to_string(), list]
    }
}
