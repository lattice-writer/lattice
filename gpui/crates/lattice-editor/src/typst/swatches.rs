//! The colour swatches a Typst source shows before its hex colour literals.

use std::sync::OnceLock;

use regex::Regex;

use super::code::{Mode, Scan, is_name_continue};

/// The colour literals in `text`'s code written with a hex string
/// (`rgb("#FF8800")`, or without the `#`, which Typst reads the same), as
/// the byte offset of `rgb` and the colour: the swatch a source shows before
/// each one.
pub fn colour_swatches(text: &str) -> Vec<(usize, gpui::Hsla)> {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    let pattern = PATTERN.get_or_init(|| {
        Regex::new(r##"rgb\s*\(\s*"#?([0-9a-fA-F]{3,8})""##).expect("a valid pattern")
    });
    let mut scan = Scan::new(text);
    pattern
        .captures_iter(text)
        .filter_map(|found| {
            let start = found.get(0)?.start();
            if text[..start]
                .chars()
                .next_back()
                .is_some_and(is_name_continue)
            {
                return None;
            }
            scan.run(start);
            if scan.mode() != Mode::Code {
                return None;
            }
            Some((start, hex_colour(found.get(1)?.as_str())?))
        })
        .collect()
}

/// `#RRGGBB`, `#RGB`, and the same with an alpha byte, as a colour.
fn hex_colour(hex: &str) -> Option<gpui::Hsla> {
    let unit = |at: usize| {
        u8::from_str_radix(&hex[at..at + 1], 16)
            .ok()
            .map(|v| v * 17)
    };
    let byte = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    let (r, g, b, a) = match hex.len() {
        3 | 4 => (
            unit(0)?,
            unit(1)?,
            unit(2)?,
            if hex.len() == 4 { unit(3)? } else { 255 },
        ),
        6 | 8 => (
            byte(0)?,
            byte(2)?,
            byte(4)?,
            if hex.len() == 8 { byte(6)? } else { 255 },
        ),
        _ => return None,
    };
    let channel = |value: u8| f32::from(value) / 255.;
    Some(
        gpui::Rgba {
            r: channel(r),
            g: channel(g),
            b: channel(b),
            a: channel(a),
        }
        .into(),
    )
}
