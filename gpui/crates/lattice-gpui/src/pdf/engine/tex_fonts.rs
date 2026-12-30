//! What the glyphs of TeX's math fonts are, for a PDF that carries no Unicode
//! map for them (older pdfTeX output). PDFium knows a glyph by its name; for
//! the names only TeX uses (`epsilon1`, `parenleftbig`, `bardbl`) it hands
//! back the glyph's slot in the font as if that were the character: a control
//! code, or a letter or digit the page does not show.
//!
//! PDFium does not say through `pdfium-render` whether it did so, so a value
//! is read as a slot only where a font with a map could not have given it.
//! Each family keeps the ASCII its own glyphs can honestly read as, and a
//! slot that happens to be one of those (CMEX's largest braces on "(" and
//! ")") stays as PDFium gave it.

/// The character a glyph of `font` stands for, where PDFium read it as `value`.
pub(super) fn tex_math_char(font: &str, value: u32) -> Option<char> {
    let slot = u8::try_from(value).ok().filter(u8::is_ascii)?;
    let ch = char::from(slot);
    // An embedded subset is named "ABCDEF+CMMI10".
    let name = font.rsplit('+').next().unwrap_or(font);
    match name.trim_end_matches(|c: char| c.is_ascii_digit()) {
        "CMMI" | "CMMIB" if !(ch.is_ascii_alphanumeric() || ".,</>".contains(ch)) => {
            math_italic(slot)
        }
        "CMSY" | "CMBSY" if !(ch.is_ascii_uppercase() || "{|}\\".contains(ch)) => {
            SYMBOLS.chars().nth(usize::from(slot))
        }
        "CMEX" if !"()[]{}|/\\".contains(ch) => extension(slot),
        _ => None,
    }
}

/// `cmmi`'s slots up to the last Greek letter.
const GREEK: &str = "ΓΔΘΛΞΠΣΥΦΨΩαβγδϵζηθικλμνξπρστυϕχψωεϑϖϱςφ";

fn math_italic(slot: u8) -> Option<char> {
    Some(match slot {
        0x00..=0x27 => return GREEK.chars().nth(usize::from(slot)),
        0x28 => '↼',
        0x29 => '↽',
        0x2a => '⇀',
        0x2b => '⇁',
        0x3f => '⋆',
        0x40 => '∂',
        0x60 => 'ℓ',
        0x7d => '℘',
        // The arrow of `\vec`, as an accent.
        0x7e => '⃗',
        _ => return None,
    })
}

/// `cmsy`'s 128 slots in order. The capitals are its calligraphic letters,
/// and slot 0x36 is the stroke `\not` sets over the next sign.
const SYMBOLS: &str = concat!(
    "−⋅×∗÷⋄±∓⊕⊖⊗⊘⊙○∘∙≍≡⊆⊇≤≥⪯⪰∼≈⊂⊃≪≫≺≻",
    "←→↑↓↔↗↘≃⇐⇒⇑⇓⇔↖↙∝′∞∈∋△▽\u{338}|∀∃¬∅ℜℑ⊤⊥",
    "ℵABCDEFGHIJKLMNOPQRSTUVWXYZ∪∩⊎∧∨",
    "⊢⊣⌊⌋⌈⌉{}⟨⟩|‖↕⇕\\≀√⨿∇∫⊔⊓⊑⊒§†‡¶♣♢♡♠",
);

/// `cmex`: delimiters in four sizes, the pieces tall ones are built from,
/// big operators, wide accents and radicals.
fn extension(slot: u8) -> Option<char> {
    Some(match slot {
        0x00 | 0x10 | 0x12 | 0x20 => '(',
        0x01 | 0x11 | 0x13 | 0x21 => ')',
        0x02 | 0x14 | 0x22 | 0x68 => '[',
        0x03 | 0x15 | 0x23 | 0x69 => ']',
        0x04 | 0x16 | 0x24 | 0x6a => '⌊',
        0x05 | 0x17 | 0x25 | 0x6b => '⌋',
        0x06 | 0x18 | 0x26 | 0x6c => '⌈',
        0x07 | 0x19 | 0x27 | 0x6d => '⌉',
        0x08 | 0x1a | 0x6e => '{',
        0x09 | 0x1b | 0x6f => '}',
        0x0a | 0x1c | 0x2a | 0x44 => '⟨',
        0x0b | 0x1d | 0x2b | 0x45 => '⟩',
        0x0c => '|',
        0x0d => '‖',
        0x0e | 0x1e | 0x2c | 0x2e => '/',
        0x0f | 0x1f | 0x2d | 0x2f => '\\',
        0x30 => '⎛',
        0x31 => '⎞',
        0x32 => '⎡',
        0x33 => '⎤',
        0x34 => '⎣',
        0x35 => '⎦',
        0x36 => '⎢',
        0x37 => '⎥',
        0x38 => '⎧',
        0x39 => '⎫',
        0x3a => '⎩',
        0x3b => '⎭',
        0x3c => '⎨',
        0x3d => '⎬',
        0x3e => '⎪',
        0x3f | 0x78 => '↑',
        0x79 => '↓',
        0x40 => '⎝',
        0x41 => '⎠',
        0x42 => '⎜',
        0x43 => '⎟',
        0x46 | 0x47 => '⨆',
        0x48 | 0x49 => '∮',
        0x4a | 0x4b => '⨀',
        0x4c | 0x4d => '⨁',
        0x4e | 0x4f => '⨂',
        0x50 | 0x58 => '∑',
        0x51 | 0x59 => '∏',
        0x52 | 0x5a => '∫',
        0x53 => '⋃',
        0x54 => '⋂',
        0x55 => '⨄',
        0x56 | 0x5e => '⋀',
        0x57 | 0x5f => '⋁',
        0x60 | 0x61 => '∐',
        0x62..=0x64 => 'ˆ',
        0x65..=0x67 => '˜',
        0x70..=0x77 => '√',
        0x7e => '⇑',
        0x7f => '⇓',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::tex_math_char;
    use crate::pdf::engine::tests::{assemble, engine};

    /// A page setting slots 13, 10 and 15 of a CMMIB10 and 13 and 16 of a
    /// CMEX10, each under a glyph name PDFium has no character for, as
    /// pdfTeX's fonts name theirs.
    fn unmapped_fonts_pdf() -> Vec<u8> {
        let content = "BT /M 10 Tf 20 50 Td <0D0A0F> Tj /E 10 Tf 40 0 Td <0D10> Tj ET";
        let font = |name: &str, first: u8, names: &str, count: usize| {
            format!(
                "<< /Type /Font /Subtype /Type1 /BaseFont /{name} /FirstChar {first} \
                 /LastChar {} /Widths [{}] \
                 /Encoding << /Type /Encoding /Differences [{names}] >> >>",
                usize::from(first) + count - 1,
                "600 ".repeat(count),
            )
        };
        assemble(&[
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] \
             /Resources << /Font << /M 5 0 R /E 6 0 R >> >> /Contents 4 0 R >>"
                .to_string(),
            format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len() + 1
            ),
            font(
                "ABCDEF+CMMIB10",
                10,
                "10 /Omegaslot 13 /gammaslot 15 /epsilon1",
                6,
            ),
            font("ABCDEF+CMEX10", 13, "13 /vextenddouble 16 /parenleftBig", 4),
        ])
    }

    // The ask, on the text every copy, search and note reads. Slots 13 and 10
    // are line ends to PDFium, which get no box unless read as letters first.
    #[test]
    fn a_page_of_unmapped_math_fonts_reads_as_its_glyphs() {
        let document = engine().new_document();
        let info = futures::executor::block_on(engine().open(document, unmapped_fonts_pdf()))
            .unwrap()
            .unwrap();
        let page = futures::executor::block_on(engine().text(document, info.generation, 0))
            .unwrap()
            .unwrap();
        let drawn: Vec<_> = page.chars.iter().filter(|ch| !ch.generated).collect();
        let text: String = drawn.iter().map(|ch| ch.ch).collect();
        assert_eq!(text, "γΩϵ‖(");
        assert!(drawn.iter().all(|ch| ch.has_box()), "{drawn:?}");
    }

    fn read(font: &str, slots: &[u8]) -> String {
        slots
            .iter()
            .map(|&slot| tex_math_char(font, u32::from(slot)).unwrap_or_else(|| char::from(slot)))
            .collect()
    }

    // The ask: no control code where the page shows a Greek letter or a large
    // delimiter. These slots are page 4 of arXiv 2006.11239v2 as PDFium reads
    // them, and its sum and norm bars.
    #[test]
    fn math_slots_without_a_unicode_map_are_the_glyphs_drawn() {
        assert_eq!(read("CMMIB10", &[0x0f, 0x0d, 0x0a]), "ϵγΩ");
        assert_eq!(
            read("ABCDEF+CMEX10", &[0, 1, 13, 16, 19, 20, 26]),
            "()‖()[{"
        );
        assert_eq!(read("CMEX10", &[b'"', b'#', b'X', b'p']), "[]∑√");
        assert_eq!(read("CMSY10", &[0, b'0', b'k', b'!', b'6']), "−′‖→\u{338}");
    }

    // A font with a map gives these as themselves, and other fonts are not
    // TeX's math fonts.
    #[test]
    fn what_a_mapped_font_reads_is_left_alone() {
        for (font, text) in [
            ("CMMI10", "xT0.,</>"),
            ("CMSY10", "NE{|}\\"),
            ("CMEX10", "()[]{}|/\\"),
            ("CMR10", "\u{b}\u{c}a1"),
            ("NimbusRomNo9L-Regu", "\u{2}a"),
        ] {
            assert_eq!(read(font, text.as_bytes()), text, "{font}");
        }
        assert_eq!(tex_math_char("CMMI10", u32::from('α')), None);
    }
}
