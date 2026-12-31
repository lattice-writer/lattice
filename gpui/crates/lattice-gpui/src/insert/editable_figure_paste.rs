//! The editable figure on the clipboard (`editableFigureFromHtml`,
//! docs/editable-figures.md): a drawing program copies `text/html` holding an
//! element whose `data-editable-figure` attribute is the manifest as JSON.
//! GPUI's clipboard carries only text and images, so the HTML is read from
//! the system pasteboard (`native::clipboard_html`).

use lattice_core::project::FigureManifest;

/// The manifest in a clipboard HTML fragment, or `None` when it holds none or
/// one this version cannot read (the plain-text fallback then pastes).
pub fn manifest_from_html(html: &str) -> Option<FigureManifest> {
    let value = attribute_value(html, "data-editable-figure")?;
    let manifest: FigureManifest = serde_json::from_str(&value).ok()?;
    (manifest.version == 1 && !manifest.outputs.is_empty()).then_some(manifest)
}

/// The decoded value of the first `name` attribute in `html`, quoted either
/// way as a browser serializes it.
fn attribute_value(html: &str, name: &str) -> Option<String> {
    let mut from = 0;
    while let Some(found) = html[from..].find(name) {
        let start = from + found + name.len();
        from = start;
        let rest = html[start..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(quote) = rest.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            continue;
        };
        let body = &rest[1..];
        let end = body.find(quote)?;
        return Some(decode_entities(&body[..end]));
    }
    None
}

/// The character references an attribute value can hold.
fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let decoded = rest.find(';').filter(|end| *end <= 10).and_then(|end| {
            let name = &rest[1..end];
            let character = match name {
                "quot" => Some('"'),
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "apos" => Some('\''),
                _ => name
                    .strip_prefix('#')
                    .and_then(|number| match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok(),
                        None => number.parse().ok(),
                    })
                    .and_then(char::from_u32),
            }?;
            Some((character, end + 1))
        });
        match decoded {
            Some((character, length)) => {
                out.push(character);
                rest = &rest[length..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"{"version":1,"name":"scheme","source":{"name":"scheme.svg","data":"PHN2Zy8+"},"outputs":[{"name":"scheme.tex","data":"eA=="}],"entry":"scheme.tex","packages":["graphicx"]}"#;

    fn html(value: &str) -> String {
        format!(
            "<meta charset=\"utf-8\"><div data-editable-figure=\"{}\">\\input{{figures/scheme}}</div>",
            value.replace('&', "&amp;").replace('"', "&quot;")
        )
    }

    #[test]
    fn a_browsers_html_yields_the_manifest() {
        let manifest = manifest_from_html(&html(JSON)).expect("manifest");
        assert_eq!(manifest.entry, "scheme.tex");
        assert_eq!(manifest.source.name, "scheme.svg");
        assert_eq!(manifest.packages, ["graphicx"]);
    }

    #[test]
    fn a_single_quoted_attribute_and_numeric_references_read() {
        let value = JSON
            .replace('"', "&#34;")
            .replace("graphicx", "&#x67;raphicx");
        let manifest = manifest_from_html(&format!("<div data-editable-figure='{value}'></div>"))
            .expect("manifest");
        assert_eq!(manifest.packages, ["graphicx"]);
    }

    // The native paste read no `preamble`, so its lines were lost unsaid.
    #[test]
    fn the_preamble_lines_are_read_and_must_be_strings() {
        let with = |preamble: &str| {
            manifest_from_html(&html(&JSON.replace(
                "\"packages\"",
                &format!("\"preamble\":{preamble},\"packages\""),
            )))
        };
        let manifest = with(r#"["\\newcounter{a}"]"#).expect("manifest");
        assert_eq!(manifest.preamble, [r"\newcounter{a}"]);
        assert!(with("[1]").is_none());
        assert!(with("\"x\"").is_none());
    }

    #[test]
    fn html_without_a_readable_manifest_is_left_to_the_text() {
        assert!(manifest_from_html("<p>\\input{figures/a}</p>").is_none());
        assert!(manifest_from_html(&html("not json")).is_none());
        assert!(
            manifest_from_html(&html(&JSON.replace("\"version\":1", "\"version\":2"))).is_none()
        );
        assert!(
            manifest_from_html(&html(&JSON.replace(
                "\"outputs\":[{\"name\":\"scheme.tex\",\"data\":\"eA==\"}]",
                "\"outputs\":[]"
            )))
            .is_none()
        );
    }
}
