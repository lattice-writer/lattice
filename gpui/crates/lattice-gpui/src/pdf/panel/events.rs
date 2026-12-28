//! What a PDF panel tells the shell.

/// What the panel tells the shell.
pub enum PdfEvent {
    /// A double-click at (`x`, `y`) PDF points from the top-left corner of
    /// page `page` (1-based) of `document`'s PDF (`None`: the live one):
    /// show its source.
    SourceAt {
        document: Option<String>,
        page: u32,
        x: f64,
        y: f64,
        word: Option<lattice_editor::latex::synctex_word::SyncTexWord>,
        figure: bool,
    },
    /// Reveal cursor in PDF, in `document`'s PDF (`None`: the live one).
    RevealCursor {
        document: Option<String>,
    },
    /// Build `document` (`None`: the project).
    Build {
        document: Option<String>,
    },
    /// A citation card's title: open the paper cited under the key.
    OpenCitation(String),
    /// A citation card's title: open the library's paper with this
    /// `paper_key` (`PdfViewEvent::OpenPaper`).
    OpenPaper(String),
    /// A citation card's Add to Papers (`PdfViewEvent::AddCitation`).
    AddCitation(String),
    /// A note's card on the PDF asked something of it.
    Annotation(crate::annotations::AnnotationRequest),
    /// A note made on this panel's PDF goes to Overleaf
    /// (`PdfViewEvent::OverleafNote`).
    OverleafNote {
        id: u64,
        path: String,
        line: usize,
        selection: String,
        quote: String,
        body: String,
    },
    /// Export review PDF…, of this panel's PDF.
    ExportReview,
    /// An Outline row: open `path` at `line`, and show it in the PDF.
    Outline {
        path: String,
        line: u32,
    },
    /// The live PDF moved into its own window, or came back.
    Detached,
    Docked,
}
