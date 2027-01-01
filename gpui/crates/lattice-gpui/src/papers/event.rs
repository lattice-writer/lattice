//! What the Papers panel asks the shell to do.

use std::path::PathBuf;

use lattice_core::papers::PaperSummary;

use super::add_sheet::facts::Page;

/// What the panel asks the shell to do.
pub enum PapersEvent {
    /// Open a reading file of the project (project-relative), at a line.
    Open { path: String, line: Option<u32> },
    /// Read a saved paper in its reader (its full text, else its overview).
    Read(Box<PaperSummary>),
    /// The pointer or the keyboard came to a readable paper's row: the
    /// writer is likely to open it (`onLikelyPaper`).
    Likely(Box<PaperSummary>),
    /// Read the paper's PDF at the 1-based `page` (a citation card's Open
    /// paper on a `\cite[p.~5]{key}`).
    ReadAt { paper: Box<PaperSummary>, page: u32 },
    /// Read a saved paper beside the document in front (Open to the side).
    ReadBeside(Box<PaperSummary>),
    /// Open Add papers, seeded with what the box holds.
    AddPapers(String),
    /// Search the literature for a title the library does not hold.
    SearchLiterature(String),
    /// Check the bibliography's references.
    CheckReferences,
    /// An import failed for want of the paper tools: offer their install.
    MissingPaperTools(String),
    /// Remove a paper's entry: the window saves what its editors hold
    /// first, then hands it back to `remove_saved`.
    Remove(Box<PaperSummary>),
    /// The library was read again: a download, an import or a removal ends so.
    Listed,
    /// A removal may have rewritten the manuscript's files.
    Removed,
    /// Refresh entry rewrote the bibliography.
    Rewritten,
    /// Fetch a stored web page again: the window saves what its editors
    /// hold first, then hands it back to `refetch_saved`.
    Refetch(Box<PaperSummary>),
    /// Write each doubled formula of a stored paper once: the window saves
    /// what its editors hold first and moves the paper's annotations.
    FixFormulas(Box<PaperSummary>),
    /// Cite the key at the caret: Add reference's "Insert cite at cursor
    /// after saving", once its import has landed.
    Cite(String),
    /// Refresh entry for the cited key: the window saves what its editors
    /// hold first, then hands it back to `refresh_saved`. The root is the
    /// project the import added to: another project's entry is not touched.
    RefreshEntry { root: PathBuf, key: String },
    /// Compare, on an added link Papers already held: Add papers lists it
    /// with the page's values beside the entry's.
    Compare {
        root: PathBuf,
        url: String,
        key: String,
        page: Page,
    },
    /// A title the box looked up, for Add reference to review: several works,
    /// or one without an entry.
    Review {
        query: String,
        resolved: Box<lattice_core::models::ResolvedCitation>,
    },
    /// Edit a paper's entry in the bibliography, as Add reference shows it.
    EditEntry(Box<PaperSummary>),
}
