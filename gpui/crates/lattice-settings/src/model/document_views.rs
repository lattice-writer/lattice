//! The views `.tex`, Markdown and `.bib` files open in.

use serde::Serialize;

use super::Choice;

choice!(
    /// How `.tex` documents draw in their editor: one choice for every
    /// `.tex` file, shared by every window (`latex-view-choice.ts`).
    LatexView { Source = "source", Visual = "visual" } default Source
);

choice!(
    /// The view every Markdown file opens in: the source, the source beside
    /// its preview, or the preview alone. One choice for every Markdown file.
    MarkdownView { Source = "source", Split = "split", Preview = "preview" } default Split
);
choice!(
    /// The view every `.bib` file opens in, chosen the same way.
    BibView { Source = "source", Split = "split", Preview = "preview" } default Source
);
