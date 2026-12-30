//! A formula's TeX as Markdown math, numbered as the page numbered it.

use super::{config::balanced, regex, squash, Converter};

impl Converter {
    pub(super) fn tex(&self, source: &str, display: bool) -> String {
        let tex = self.config.borrow_mut().learn(source);
        let tex = self.config.borrow().expand(&tex);
        let mut tex = self.references_to_equations(tex.trim());
        if tex.is_empty() {
            return String::new();
        }
        if display && self.config.borrow().numbered {
            for kind in ["equation", "align", "gather"] {
                tex = self.number(&tex, kind);
            }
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

    fn number(&self, tex: &str, kind: &str) -> String {
        let (open, close) = (format!("\\begin{{{kind}}}"), format!("\\end{{{kind}}}"));
        let (Some(start), Some(end)) = (tex.find(&open), tex.find(&close)) else {
            return tex.to_string();
        };
        let Some(body) = tex.get(start + open.len()..end) else {
            return tex.to_string();
        };
        let rows: Vec<String> = rows(kind, body)
            .iter()
            .map(|row| {
                if !takes_number(row) {
                    return row.to_string();
                }
                self.equation.set(self.equation.get() + 1);
                format!("{} \\tag{{{}}}", row.trim_end(), self.equation.get())
            })
            .collect();
        let separator = if kind == "equation" { "" } else { "\\\\" };
        format!(
            "{}{open}{}{close}{}",
            &tex[..start],
            rows.join(separator),
            &tex[end + close.len()..]
        )
    }

    /// `\ref` and `\eqref` as the number the label's equation was given.
    pub(super) fn references_to_equations(&self, text: &str) -> String {
        if !text.contains("ref{") {
            return text.to_string();
        }
        regex!(r"\\(eq)?ref\{([^}]+)\}")
            .replace_all(text, |found: &regex::Captures| match self.labels.get(&found[2]) {
                Some(number) if found.get(1).is_some() => format!("({number})"),
                Some(number) => number.to_string(),
                None => found[0].to_string(),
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

pub(super) fn takes_number(row: &str) -> bool {
    !(row.trim().is_empty() || row.contains("\\notag") || row.contains("\\nonumber"))
}

/// The rows of an environment: `\\` outside any inner environment ends one.
pub(super) fn rows<'a>(kind: &str, body: &'a str) -> Vec<&'a str> {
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
