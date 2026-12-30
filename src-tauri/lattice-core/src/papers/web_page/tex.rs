//! A formula's TeX as Markdown math, numbered as the page numbered it.

use super::{config::balanced, regex, squash, text::escape, Converter};

/// The environments MathJax numbers; their starred forms are not among them.
const NUMBERED: [&str; 6] = ["equation", "align", "gather", "multline", "eqnarray", "alignat"];

/// Tags naming tags are followed this far.
const DEEPEST_TAG: usize = 4;

/// What a reference to an equation shows.
pub(super) enum Label {
    Number(usize),
    /// The author's own `\tag`.
    Tag(String),
}

/// A `\ref` or `\eqref` waiting for its equation.
pub(super) struct Held {
    bracketed: bool,
    in_formula: bool,
    label: String,
    /// What to write when no equation has the label.
    typed: String,
}

impl Label {
    fn shown(&self, bracketed: bool, in_formula: bool) -> String {
        let wrap = |text: &str| match bracketed {
            true => format!("({text})"),
            false => text.to_string(),
        };
        match self {
            Label::Number(number) => wrap(&number.to_string()),
            // A tag is words, which a formula would set as italic letters and
            // minus signs.
            Label::Tag(tag) if in_formula => format!("\\text{{{}}}", without_dollars(&wrap(tag))),
            // Its own `$…$` stay formulas; the rest is the page's text.
            Label::Tag(tag) => {
                let parts: Vec<&str> = tag.split('$').collect();
                let paired = parts.len() % 2 == 1;
                let written: Vec<String> = match paired {
                    true => parts
                        .iter()
                        .enumerate()
                        .map(|(at, part)| match at % 2 {
                            0 => escape(part, Some('(')),
                            _ => part.to_string(),
                        })
                        .collect(),
                    false => vec![escape(tag, Some('('))],
                };
                wrap(&written.join("$"))
            }
        }
    }
}

impl Converter {
    pub(super) fn tex(&self, source: &str, display: bool) -> String {
        // The page's own text must not pass for a held reference.
        let tex = self.config.borrow_mut().learn(&source.replace('\u{3}', ""));
        let tex = self.config.borrow().expand(&tex);
        let mut tex = self.hold_references(tex.trim(), true);
        if tex.is_empty() {
            return String::new();
        }
        if display {
            tex = self.number(&tex);
        }
        let dropped = regex!(
            r"\\label\{[^}]*\}|\\require\{[^}]*\}|\\(?:up|left)root\{[^}]*\}|\\(?:begin|end)\{equation\*?\}"
        );
        tex = braced_scripts(&dropped.replace_all(&tex, ""));
        // KaTeX lacks these two environments; its nearest ones lay out alike.
        for (from, to) in [
            ("multline*", "gathered"),
            ("multline", "gathered"),
            ("eqnarray*", "aligned"),
            ("eqnarray", "aligned"),
        ] {
            tex = tex.replace(&format!("{{{from}}}"), &format!("{{{to}}}"));
        }
        let tex = without_dollars(regex!(r"\n\s*\n").replace_all(tex.trim(), "\n").as_ref());
        // Trimming the space of a closing `\ ` leaves a backslash with nothing to escape.
        let slashes = tex.len() - tex.trim_end_matches('\\').len();
        let tex = tex[..tex.len() - slashes % 2].trim_end();
        if display {
            format!("\u{1}$$\n{tex}\n$$\u{1}")
        } else {
            format!("${}$", squash(tex))
        }
    }

    /// `tex`, one display formula, numbered as the page's math program numbered
    /// it, each label remembered as what a reference to it shows. A row the
    /// author tagged keeps that tag and takes no number.
    fn number(&self, tex: &str) -> String {
        let (numbered, every) = {
            let config = self.config.borrow();
            (config.numbered, config.every)
        };
        let environment = NUMBERED.iter().find_map(|kind| {
            let (open, close) = (format!("\\begin{{{kind}}}"), format!("\\end{{{kind}}}"));
            let start = tex.find(&open)?;
            let end = tex.rfind(&close).filter(|end| *end >= start + open.len())?;
            Some((*kind, start, start + open.len(), end, end + close.len()))
        });
        let Some((kind, start, inside, end, after)) = environment else {
            let starred = regex!(r"^\\begin\{\w+\*\}").is_match(tex);
            return self.row(tex, every && !starred);
        };
        let body = &tex[inside..end];
        // One number for the whole of it, and KaTeX takes its tag outside.
        if kind == "multline" {
            return self.row(tex, numbered);
        }
        let rows: Vec<String> =
            rows(kind, body).iter().map(|row| self.row(row, numbered)).collect();
        let separator = if kind == "equation" { "" } else { "\\\\" };
        // `eqnarray` is drawn as `aligned`, which takes no tag on each row.
        let drawn = if kind == "eqnarray" && numbered { "align" } else { kind };
        format!(
            "{}\\begin{{{drawn}}}{}\\end{{{drawn}}}{}",
            &tex[..start],
            rows.join(separator),
            &tex[after..]
        )
    }

    /// One row of a display formula, with its number when it takes one.
    fn row(&self, row: &str, numbers: bool) -> String {
        let written = regex!(r"\\tag\*?\s*\{").find(row).and_then(|found| {
            let group = balanced(&row[found.end() - 1..])?;
            Some(group[1..group.len() - 1].to_string())
        });
        let bare = regex!(r"\\(?:require|label)\{[^}]*\}").replace_all(row, "");
        let mut out = row.to_string();
        let shown = match written {
            Some(tag) => Label::Tag(squash(&tag)),
            None if numbers && takes_number(&bare) => {
                self.equation.set(self.equation.get() + 1);
                out = format!("{} \\tag{{{}}}", row.trim_end(), self.equation.get());
                Label::Number(self.equation.get())
            }
            None => return out,
        };
        if let Some(label) = regex!(r"\\label\{([^}]+)\}").captures(row) {
            self.labels.borrow_mut().insert(label[1].to_string(), shown);
        }
        out
    }

    /// `\ref` and `\eqref` held back until every equation has its number: a
    /// page may refer to one further down.
    pub(super) fn hold_references(&self, text: &str, in_formula: bool) -> String {
        if !text.contains("ref{") {
            return text.to_string();
        }
        regex!(r"\\(eq)?ref\{([^}]+)\}")
            .replace_all(text, |found: &regex::Captures| {
                let typed = match in_formula {
                    true => found[0].to_string(),
                    false => escape(&found[0], None),
                };
                let mut held = self.held.borrow_mut();
                held.push(Held {
                    bracketed: found.get(1).is_some(),
                    in_formula,
                    label: found[2].to_string(),
                    typed,
                });
                format!("\u{3}{}\u{3}", held.len() - 1)
            })
            .into_owned()
    }

    /// The held references as the numbers or tags their equations were given.
    pub(super) fn fill_references(&self, body: &str) -> String {
        self.fill(body, None, 0)
    }

    /// An author's tag may itself refer to an equation, and is then filled for
    /// the place the tag is named in; one that names itself stops at `depth`.
    fn fill(&self, text: &str, place: Option<bool>, depth: usize) -> String {
        let (held, labels) = (self.held.borrow(), self.labels.borrow());
        regex!("\u{3}([0-9]+)\u{3}")
            .replace_all(text, |found: &regex::Captures| {
                let Some(held) = found[1].parse::<usize>().ok().and_then(|at| held.get(at)) else {
                    return found[0].to_string();
                };
                let in_formula = place.unwrap_or(held.in_formula);
                match labels.get(&held.label) {
                    Some(label) if depth < DEEPEST_TAG => {
                        let shown = label.shown(held.bracketed, in_formula);
                        self.fill(&shown, Some(in_formula), depth + 1)
                    }
                    _ => held.typed.clone(),
                }
            })
            .into_owned()
    }
}

/// MathJax draws `x_\tilde{y}`; KaTeX wants the whole subscript braced.
fn braced_scripts(tex: &str) -> String {
    let bare = regex!(
        r"[_^]\s*(\\(?:tilde|hat|bar|vec|dot|ddot|check|widehat|widetilde|overline|mathbf|mathbb|mathcal|mathrm|boldsymbol|text)\s*)\{"
    );
    let mut out = String::new();
    let mut copied = 0;
    for found in bare.captures_iter(tex) {
        let command = found.get(1).unwrap();
        let brace = found.get(0).unwrap().end() - 1;
        let Some(argument) = balanced(&tex[brace..]) else { continue };
        if command.start() < copied {
            continue;
        }
        let end = brace + argument.len();
        out.push_str(&tex[copied..command.start()]);
        out.push_str(&format!("{{{}}}", &tex[command.start()..end]));
        copied = end;
    }
    out.push_str(&tex[copied..]);
    out
}

/// A `$` left in the TeX would end the formula early and put the rest of it on
/// the page as Markdown. `\text{$x$}` is written with `\(…\)` instead.
fn without_dollars(tex: &str) -> String {
    let mut bare = Vec::new();
    let mut escaped = false;
    for (at, c) in tex.char_indices() {
        if c == '$' && !escaped {
            bare.push(at);
        }
        escaped = c == '\\' && !escaped;
    }
    let paired = bare.len() - bare.len() % 2;
    let mut out = String::new();
    let mut copied = 0;
    for (index, at) in bare.into_iter().enumerate() {
        out.push_str(&tex[copied..at]);
        out.push_str(match index {
            _ if index >= paired => "\\$",
            _ if index % 2 == 0 => "\\(",
            _ => "\\)",
        });
        copied = at + 1;
    }
    out.push_str(&tex[copied..]);
    out
}

fn takes_number(row: &str) -> bool {
    !(row.trim().is_empty() || row.contains("\\notag") || row.contains("\\nonumber"))
}

/// The rows of an environment: `\\` outside any inner environment ends one.
fn rows<'a>(kind: &str, body: &'a str) -> Vec<&'a str> {
    if kind == "equation" {
        return vec![body];
    }
    let bytes = body.as_bytes();
    let (mut out, mut start, mut depth) = (Vec::new(), 0, 0i32);
    let mut i = 0;
    while i < bytes.len() {
        let rest = &bytes[i..];
        if rest.starts_with(b"\\begin") {
            depth += 1;
            i += 6;
        } else if rest.starts_with(b"\\end") {
            depth -= 1;
            i += 4;
        } else if rest.starts_with(b"\\\\") && depth == 0 {
            out.push(&body[start..i]);
            i += 2;
            start = i;
        } else if bytes[i] == b'\\' && bytes.get(i + 1).is_some_and(u8::is_ascii) {
            i += 2;
        } else {
            i += 1;
        }
    }
    out.push(&body[start..]);
    out
}
