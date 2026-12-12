//! The kinds of file the tree, tabs and pickers draw a glyph for, and the
//! colours a palette gives each.

use gpui::Hsla;

use super::{Appearance, ColorToken, Palette};
use crate::tokens::*;

/// The kinds of file the tree, tabs and pickers draw a glyph for
/// (`src/components/ui/file-glyphs.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GlyphKind {
    Tex,
    Style,
    Bib,
    Markdown,
    Pdf,
    Image,
    Board,
    Sheet,
    Slides,
    Code,
    Config,
    Text,
    Folder,
}

impl GlyphKind {
    /// A file's kind by its extension, the longest first (`synctex.gz` before
    /// `gz`), as the app's tree resolves it.
    pub fn for_name(name: &str) -> GlyphKind {
        const KINDS: &[(GlyphKind, &[&str])] = &[
            (
                GlyphKind::Tex,
                &[
                    "tex",
                    "ltx",
                    "latex",
                    "tikz",
                    "aux",
                    "synctex",
                    "synctex.gz",
                    "dtx",
                    "ins",
                ],
            ),
            (
                GlyphKind::Style,
                &["sty", "sty.txt", "cls", "clo", "bst", "bbx", "cbx", "lbx"],
            ),
            (GlyphKind::Bib, &["bib", "bbl", "bcf", "blg"]),
            (GlyphKind::Markdown, &["md", "markdown", "mdx"]),
            (GlyphKind::Pdf, &["pdf"]),
            (
                GlyphKind::Image,
                &[
                    "png", "jpg", "jpeg", "gif", "svg", "eps", "webp", "tif", "tiff",
                ],
            ),
            (GlyphKind::Board, &["excalidraw", "tldr"]),
            (GlyphKind::Sheet, &["lattice-sheet", "csv", "tsv", "xlsx"]),
            (
                GlyphKind::Code,
                &[
                    "html", "htm", "js", "mjs", "ts", "tsx", "jsx", "py", "r", "jl", "sh", "css",
                ],
            ),
            (
                GlyphKind::Config,
                &["json", "toml", "yaml", "yml", "ini", "cfg", "xml", "lock"],
            ),
        ];
        let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
        let lower = name.to_lowercase();
        let segments: Vec<&str> = lower.split('.').collect();
        for start in 1..segments.len() {
            let extension = segments[start..].join(".");
            for (kind, extensions) in KINDS {
                if extensions.contains(&extension.as_str()) {
                    return *kind;
                }
            }
        }
        GlyphKind::Text
    }

    fn token(self) -> Option<ColorToken> {
        Some(match self {
            GlyphKind::Tex => COLOR_GLYPH_TEX,
            GlyphKind::Style => COLOR_GLYPH_STYLE,
            GlyphKind::Bib => COLOR_GLYPH_BIB,
            GlyphKind::Markdown => COLOR_GLYPH_MARKDOWN,
            GlyphKind::Pdf => COLOR_GLYPH_PDF,
            GlyphKind::Image => COLOR_GLYPH_IMAGE,
            GlyphKind::Board => COLOR_GLYPH_BOARD,
            GlyphKind::Sheet => COLOR_GLYPH_SHEET,
            GlyphKind::Slides => COLOR_GLYPH_SLIDES,
            GlyphKind::Code => COLOR_GLYPH_CODE,
            GlyphKind::Config => COLOR_GLYPH_CONFIG,
            GlyphKind::Folder => COLOR_GLYPH_FOLDER,
            GlyphKind::Text => return None,
        })
    }
}

impl Palette {
    /// A file glyph's stroke, and the tint its body is filled with: 16% of
    /// the hue in light, 20% in dark (18% for a folder in the tree).
    pub fn glyph(&self, kind: GlyphKind) -> (Hsla, Hsla) {
        let hue = match kind.token() {
            Some(token) => token.get(self.appearance),
            None => COLOR_TEXT_SECONDARY.get(self.appearance),
        };
        let tint = match (kind, self.appearance) {
            (GlyphKind::Folder, _) => 0.18,
            (_, Appearance::Light) => 0.16,
            (_, Appearance::Dark) => 0.20,
        };
        (hue.hsla(), hue.alpha(tint))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_kinds_resolve_by_their_longest_extension() {
        assert_eq!(GlyphKind::for_name("main.tex"), GlyphKind::Tex);
        assert_eq!(GlyphKind::for_name("main.synctex.gz"), GlyphKind::Tex);
        assert_eq!(
            GlyphKind::for_name("attention-results.lattice-sheet"),
            GlyphKind::Sheet
        );
        assert_eq!(GlyphKind::for_name("project.toml"), GlyphKind::Config);
        assert_eq!(GlyphKind::for_name("README"), GlyphKind::Text);
        assert_eq!(GlyphKind::for_name("dir/Figure.PNG"), GlyphKind::Image);
    }
}
