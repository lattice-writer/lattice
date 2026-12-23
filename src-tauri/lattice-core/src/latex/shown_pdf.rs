//! The PDF on screen and its SyncTeX map, put back when a build leaves none.
//!
//! pdfTeX deletes the root document's SyncTeX file when a run ends in a fatal
//! error ("no output PDF file produced": a missing `\input` in nonstop mode, a
//! document that never reaches `\end{document}`, any error under Stop on first
//! error), and its PDF too once it has shipped out a page of it. The preview
//! keeps showing the PDF it last read, but SyncTeX reads these files from
//! disk, so every click on that PDF failed until the error was fixed. Each
//! build that writes a PDF leaves a copy here (an APFS clone, so neither time
//! nor space until the next build rewrites the PDF), and a build that leaves
//! none puts the copy back, as one that leaves the PDF without its map puts
//! back the map. Each root document's PDF is also remembered by hash, so a
//! build notices one that something else wrote over since (`replaced`), and
//! the engine and rc file the pass that wrote it ran with (`typeset`): TeX's
//! log cannot say, since a later build that writes no PDF overwrites it.
//!
//! The copy is per document: the preview keeps a tab open for each root
//! document built (a manuscript and its supplement), and each tab shows,
//! and clicks through to, its own document's last build. The copy is also
//! what such a tab reads (`kept`) when the project opens again: it is this
//! copy's build by construction, where the PDF beside the document may be a
//! collaborator's that a sync brought in.

use super::aux_files::{self, AuxFiles, SYNCTEX};
use super::build::engine_choice;
use crate::project;
use crate::project_fs::ProjectDir;
use crate::util::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const DIRECTORY: &str = ".research/cache/shown-pdf";
/// Each root document's PDF as this copy's last build of it left it: its
/// SHA-256 (`replaced`) and what typeset it. One entry per document, as for the copies above,
/// so building another root document or a standalone figure in between
/// never forgets it.
const HASHES: &str = ".research/cache/build-pdf-hashes.json";

/// The engines behind one PDF, as the manifest and TeX's banner spell them.
#[derive(Serialize, Deserialize)]
pub(super) struct Typeset {
    /// The engine the build was asked for.
    pub asked: String,
    /// The engine that ran, where an rc file may have picked another.
    pub used: Option<String>,
    /// The project's rc files that pass read (`engine_choice::rc_digest`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rc: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Built {
    sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    typeset: Option<Typeset>,
}

/// Records written before engines were noted are the bare hash.
#[derive(Deserialize)]
#[serde(untagged)]
enum Stored {
    Built(Built),
    Digest(String),
}

/// After a latexmk run asked for `engine`, having read the rc files `rc`, wrote
/// the PDF of `document`: note what typeset it, and keep it with the map that
/// same run left. Only a run that wrote the PDF may call this, so no other
/// one's log vouches for it.
pub(super) fn authored(root: &Path, document: &str, engine: &str, rc: Option<String>) {
    let pdf = root.join(document).with_extension("pdf");
    let Ok(bytes) = fs::read(&pdf) else { return };
    let used = engine_choice::engine_of_log(root, document).map(str::to_string);
    keep(root, document, &pdf, &root.join(DIRECTORY).join(document).with_extension("pdf"));
    let typeset = Some(Typeset { asked: engine.to_string(), used, rc });
    record(root, document, Some(Built { sha256: sha256_hex(bytes), typeset }));
}

/// What typeset the last recorded PDF of `document`, when its bytes are those
/// of `sha256`: `None` when they are not.
pub(super) fn recorded(root: &Path, document: &str, sha256: &str) -> Option<Option<Typeset>> {
    let built = read_records(root).remove(document)?;
    (built.sha256 == sha256).then_some(built.typeset)
}

/// `document`'s record and kept copy, held while a trial build that may be
/// thrown away writes over them.
pub(super) struct Held {
    built: Option<Built>,
    kept: [(PathBuf, Option<Vec<u8>>); 3],
}

pub(super) fn hold(root: &Path, document: &str) -> Held {
    let kept = root.join(DIRECTORY).join(document);
    let kept = ["pdf", SYNCTEX[0], SYNCTEX[1]].map(|extension| {
        let path = kept.with_extension(extension);
        let bytes = fs::read(&path).ok();
        (path, bytes)
    });
    Held { built: read_records(root).remove(document), kept }
}

pub(super) fn put_back(root: &Path, document: &str, held: Held) {
    for (path, bytes) in held.kept {
        let _ = match bytes {
            Some(bytes) => fs::write(&path, bytes),
            None => fs::remove_file(&path),
        };
    }
    record(root, document, held.built);
}

/// What typeset `pdf`, a PDF of `document` or a copy of one. `None` unless a
/// build here is known to have written those very bytes.
pub(super) fn typeset(root: &Path, document: &str, pdf: &Path) -> Option<Typeset> {
    let built = read_records(root).remove(document)?;
    let bytes = fs::read(pdf).ok()?;
    built.typeset.filter(|_| sha256_hex(bytes) == built.sha256)
}

/// After a build of `document` (relative to `root`) in `layout`: keep the PDF
/// it wrote, or put back the last one when it wrote none, with its map where
/// `layout` keeps maps (`aux_files`); a PDF the build left untouched gets its
/// map back. Returns whether it put one back.
pub(super) fn settle(root: &Path, document: &str, wrote_pdf: bool, layout: AuxFiles) -> bool {
    let pdf = root.join(document).with_extension("pdf");
    let kept = root.join(DIRECTORY).join(document).with_extension("pdf");
    if wrote_pdf {
        // pdfTeX opens the PDF at the first page it ships out, so a run that
        // stops on a fatal error before one (a missing `\input` in nonstop
        // mode) leaves the last build's PDF in place and still deletes the
        // SyncTeX map. Every double-click on that PDF then failed with "no
        // SyncTeX data" until the document compiled again; the copy of that
        // same PDF kept its map.
        if aux_files::synctex(root, document).is_none()
            && built_here(root, document, &pdf)
            && restore_map(root, document, layout, &kept)
        {
            return true;
        }
        // The run that wrote it has already kept it (`authored`), so its copy
        // stands; other documents deleted since are still forgotten.
        if kept.is_file() && built_here(root, document, &pdf) {
            let directory = root.join(DIRECTORY);
            forget_deleted(root, &directory, &directory);
        } else {
            keep(root, document, &pdf, &kept);
        }
        record_hash(root, document, &pdf);
        false
    } else {
        !pdf.exists() && restore(root, document, layout, &kept, &pdf)
    }
}

/// Whether the PDF of `document` is no longer the one this copy's last build
/// of it left: something other than a build wrote over it since. An Overleaf
/// sync or a `git pull` that brings in a collaborator's PDF leaves the
/// sources as they were, so latexmk finds nothing to do and the preview would
/// show their build as this one's. `false` when no build here has recorded
/// that document's PDF, so a first build never typesets twice.
pub(super) fn replaced(root: &Path, document: &str) -> bool {
    let Some(recorded) = built_pdf_digest(root, document) else { return false };
    let pdf = root.join(document).with_extension("pdf");
    fs::read(pdf).is_ok_and(|bytes| sha256_hex(bytes) != recorded)
}

/// The SHA-256 of the PDF this copy's last build of `document` left, as
/// [`replaced`] compares it: what a viewer holding those bytes shows.
pub fn built_pdf_digest(root: &Path, document: &str) -> Option<String> {
    read_records(root).remove(document).map(|built| built.sha256)
}

/// Each PDF this copy's last build of its document left, by path relative
/// to `root` (`cvpr/main.pdf`) → SHA-256. A file whose bytes still match is
/// this copy's untouched build output, not something a writer made: Overleaf
/// sync never lets one raise a both-sides conflict (`overleaf::sync`).
pub(crate) fn built_pdfs(root: &Path) -> BTreeMap<String, String> {
    (read_records(root).into_iter())
        .filter_map(|(document, built)| {
            let document = document.replace('\\', "/");
            let (stem, extension) = document.rsplit_once('.')?;
            let tex = extension.eq_ignore_ascii_case("tex") && !stem.is_empty();
            tex.then(|| (format!("{stem}.pdf"), built.sha256))
        })
        .collect()
}

/// Record the PDF beside `document` as this copy's build of it, as a build
/// that wrote it does.
#[cfg(test)]
pub(crate) fn record_build(root: &Path, document: &str) {
    record_hash(root, document, &root.join(document).with_extension("pdf"));
}

fn read_records(root: &Path) -> BTreeMap<String, Built> {
    let raw = fs::read(root.join(HASHES)).unwrap_or_default();
    let stored: BTreeMap<String, Stored> = serde_json::from_slice(&raw).unwrap_or_default();
    (stored.into_iter())
        .map(|(document, stored)| match stored {
            Stored::Built(built) => (document, built),
            Stored::Digest(sha256) => (document, Built { sha256, typeset: None }),
        })
        .collect()
}

/// Record the PDF at `pdf` as `document`'s, keeping what is known to have
/// typeset those same bytes.
fn record_hash(root: &Path, document: &str, pdf: &Path) {
    let Ok(bytes) = fs::read(pdf) else { return };
    let sha256 = sha256_hex(bytes);
    let typeset = (read_records(root).remove(document))
        .filter(|built| built.sha256 == sha256)
        .and_then(|built| built.typeset);
    record(root, document, Some(Built { sha256, typeset }));
}

/// Write or drop `document`'s record, and forget documents whose `.tex` is gone.
fn record(root: &Path, document: &str, built: Option<Built>) {
    let mut records = read_records(root);
    records.retain(|other, _| root.join(other).is_file());
    match built {
        Some(built) => records.insert(document.to_string(), built),
        None => records.remove(document),
    };
    let Ok(json) = serde_json::to_vec_pretty(&records) else { return };
    // Through the project's handle, which writes through no link a clone holds.
    let written = ProjectDir::open(root).and_then(|dir| dir.atomic_write(HASHES, &json));
    if let Err(error) = written {
        log::warn!("could not record {document}'s PDF: {error}");
    }
}

/// The last PDF this copy built of `document`, if a build here left one:
/// what its preview tab shows when no build of it ran this session. `None`
/// for a path that is not a project-relative `.tex` name.
pub(super) fn kept(root: &Path, document: &str) -> Option<PathBuf> {
    let relative = Path::new(document);
    let tex = relative.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("tex"));
    (tex && project::stays_inside(relative))
        .then(|| root.join(DIRECTORY).join(relative).with_extension("pdf"))
        .filter(|kept| kept.is_file())
}

/// Each root document keeps its own copy, replaced by its next build; copies
/// of documents whose `.tex` is gone are dropped, so a project holds one per
/// root document at most.
fn keep(root: &Path, document: &str, pdf: &Path, kept: &Path) {
    let directory = root.join(DIRECTORY);
    forget_deleted(root, &directory, &directory);
    for extension in ["pdf", SYNCTEX[0], SYNCTEX[1]] {
        let _ = fs::remove_file(kept.with_extension(extension));
    }
    let Some(parent) = kept.parent() else { return };
    if fs::create_dir_all(parent).is_err() || clone(pdf, kept).is_err() {
        return;
    }
    if let Some(synctex) = aux_files::synctex(root, document) {
        let _ = clone(&synctex, &with_synctex(kept, &synctex));
    }
}

/// Remove the copies under `folder` whose document (the same path under
/// `root`, as a `.tex`) no longer exists.
fn forget_deleted(root: &Path, directory: &Path, folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            forget_deleted(root, directory, &path);
            continue;
        }
        let Ok(relative) = path.strip_prefix(directory) else { continue };
        // `a.synctex.gz` belongs to `a.tex`, as `a.pdf` does.
        let name = relative.to_string_lossy();
        let stem = SYNCTEX
            .iter()
            .chain(["pdf"].iter())
            .find_map(|extension| name.strip_suffix(&format!(".{extension}")));
        if stem.is_some_and(|stem| !root.join(format!("{stem}.tex")).is_file()) {
            let _ = fs::remove_file(&path);
        }
    }
}

fn restore(root: &Path, document: &str, layout: AuxFiles, kept: &Path, pdf: &Path) -> bool {
    if clone(kept, pdf).is_err() {
        return false;
    }
    // A map from another build would point clicks at the wrong lines.
    aux_files::remove_synctex(root, document);
    restore_map(root, document, layout, kept);
    true
}

/// Put the map kept with `kept` where `layout` keeps `document`'s maps.
/// Whether there was one to put back.
fn restore_map(root: &Path, document: &str, layout: AuxFiles, kept: &Path) -> bool {
    let Some(synctex) = synctex_of(kept) else { return false };
    let gz = synctex.extension().is_some_and(|extension| extension == "gz");
    let target = aux_files::synctex_in(root, document, layout, gz);
    target.parent().is_some_and(|parent| fs::create_dir_all(parent).is_ok())
        && clone(&synctex, &target).is_ok()
}

/// Whether `pdf` holds the bytes this copy's last build of `document` left.
fn built_here(root: &Path, document: &str, pdf: &Path) -> bool {
    built_pdf_digest(root, document)
        .is_some_and(|recorded| fs::read(pdf).is_ok_and(|bytes| sha256_hex(bytes) == recorded))
}

fn synctex_of(pdf: &Path) -> Option<PathBuf> {
    SYNCTEX.iter().map(|extension| pdf.with_extension(extension)).find(|path| path.is_file())
}

/// `pdf`'s SyncTeX file with the same extension as `synctex`.
fn with_synctex(pdf: &Path, synctex: &Path) -> PathBuf {
    let gz = synctex.extension().is_some_and(|extension| extension == "gz");
    pdf.with_extension(if gz { SYNCTEX[0] } else { SYNCTEX[1] })
}

/// `fs::copy` clones on APFS only into a path that does not exist yet.
fn clone(from: &Path, to: &Path) -> std::io::Result<()> {
    let _ = fs::remove_file(to);
    fs::copy(from, to).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    const BESIDE: AuxFiles = AuxFiles::Beside;

    #[test]
    fn a_build_that_writes_no_pdf_gets_the_last_one_and_its_map_back() {
        let root = TempDir::new("shown-pdf");
        root.write("paper/main.pdf", "%PDF-1.5 first");
        root.write("paper/main.synctex.gz", "first map");
        assert!(!settle(&root, "paper/main.tex", true, BESIDE));

        // The next build ends in a fatal error: pdfTeX deleted both.
        fs::remove_file(root.join("paper/main.pdf")).unwrap();
        fs::remove_file(root.join("paper/main.synctex.gz")).unwrap();
        assert!(settle(&root, "paper/main.tex", false, BESIDE));
        let read = |path: &str| fs::read_to_string(root.join(path)).unwrap();
        assert_eq!(read("paper/main.pdf"), "%PDF-1.5 first");
        assert_eq!(read("paper/main.synctex.gz"), "first map");

        // A PDF still on disk (a stopped build's) is left alone.
        root.write("paper/main.pdf", "%PDF-1.5 partial");
        assert!(!settle(&root, "paper/main.tex", false, BESIDE));
        assert_eq!(read("paper/main.pdf"), "%PDF-1.5 partial");
    }

    /// pdfTeX (TeX Live 2026) run by latexmk on a document whose chapter
    /// `\input`s a missing file left the PDF as the build before wrote it and
    /// deleted `main.synctex.gz`.
    #[test]
    fn a_build_that_stops_before_its_first_page_gets_its_pdfs_map_back() {
        let root = TempDir::new("shown-pdf");
        root.write("main.tex", "\\documentclass{article}");
        root.write("main.pdf", "%PDF-1.5 built");
        root.write("main.synctex.gz", "built map");
        assert!(!settle(&root, "main.tex", true, BESIDE));

        fs::remove_file(root.join("main.synctex.gz")).unwrap();
        assert!(settle(&root, "main.tex", true, BESIDE));
        let read = |path: &str| fs::read_to_string(root.join(path)).unwrap();
        assert_eq!(read("main.pdf"), "%PDF-1.5 built");
        assert_eq!(read("main.synctex.gz"), "built map");

        // So does the next such build: the copy kept its map.
        fs::remove_file(root.join("main.synctex.gz")).unwrap();
        assert!(settle(&root, "main.tex", true, BESIDE));
        assert_eq!(read("main.synctex.gz"), "built map");
    }

    /// The approved engine plan: a PDF counts as an engine's only when a
    /// build that wrote it ran with that engine, whatever later builds leave in
    /// TeX's log. Seeded, so a failing order replays.
    #[test]
    fn only_the_run_that_wrote_a_pdf_says_what_typeset_it() {
        const ENGINES: [(&str, &str); 3] =
            [("pdf", "pdfTeX"), ("xelatex", "XeTeX"), ("lualatex", "LuaHBTeX")];
        let mut seed: u64 = 0x1a77_1ce5;
        let mut below = |bound: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % bound
        };
        for case in 0..40 {
            let root = TempDir::new("shown-pdf-rule");
            root.write("main.tex", "\\documentclass{article}");
            // What each PDF's bytes were asked of and typeset with.
            let mut written: BTreeMap<String, (&str, &str)> = BTreeMap::new();
            let mut kept_bytes: Option<String> = None;
            for step in 0..24 {
                let (engine, _) = ENGINES[below(3) as usize];
                // An rc file may run another engine than the one asked for.
                let (ran, banner) = ENGINES[below(3) as usize];
                let op = below(4);
                let bytes = format!("%PDF-1.5 {case}-{step}");
                match op {
                    // A run writes the PDF.
                    0 => {
                        root.write("main.pdf", &bytes);
                        root.write("main.log", format!("This is {banner}, run {step}"));
                        authored(&root, "main.tex", engine, None);
                        settle(&root, "main.tex", true, BESIDE);
                        written.insert(bytes.clone(), (engine, ran));
                        kept_bytes = Some(bytes);
                    }
                    // A run fails: its log, and no PDF of its own.
                    1 => {
                        root.write("main.log", format!("This is {banner}, failed {step}"));
                        let has_pdf = root.join("main.pdf").is_file();
                        settle(&root, "main.tex", has_pdf, BESIDE);
                        if has_pdf {
                            kept_bytes = fs::read_to_string(root.join("main.pdf")).ok();
                        }
                    }
                    // A run deletes the PDF and the last one comes back.
                    2 => {
                        let _ = fs::remove_file(root.join("main.pdf"));
                        root.write("main.log", format!("This is {banner}, deleted {step}"));
                        settle(&root, "main.tex", false, BESIDE);
                        let back = fs::read_to_string(root.join("main.pdf")).ok();
                        assert_eq!(back, kept_bytes, "case {case} step {step}: restored");
                    }
                    // Something else writes the PDF.
                    _ => {
                        root.write("main.pdf", &bytes);
                    }
                }
                let now = fs::read_to_string(root.join("main.pdf")).ok();
                let said = typeset(&root, "main.tex", &root.join("main.pdf"));
                let expected = now.as_ref().and_then(|bytes| written.get(bytes).copied());
                // A record follows the last PDF settled, so bytes from before
                // it are unknown, never another engine's.
                if now == kept_bytes {
                    assert_eq!(
                        said.map(|typeset| (typeset.asked, typeset.used)),
                        expected.map(|(asked, ran)| (asked.to_string(), Some(ran.to_string()))),
                        "case {case} step {step}"
                    );
                } else {
                    assert!(said.is_none(), "case {case} step {step}: unrecorded bytes");
                }
            }
        }
    }

    #[test]
    fn a_pdf_written_over_since_the_last_build_reads_as_replaced() {
        let root = TempDir::new("shown-pdf");
        assert!(!replaced(&root, "cvpr/main.tex"), "no PDF and no copy");
        root.write("cvpr/main.pdf", "%PDF-1.5 mine");
        assert!(!replaced(&root, "cvpr/main.tex"), "no build has left a copy yet");
        settle(&root, "cvpr/main.tex", true, BESIDE);
        assert!(!replaced(&root, "cvpr/main.tex"));

        // A collaborator's build, pulled in by a sync: same size, other bytes.
        root.write("cvpr/main.pdf", "%PDF-1.5 them");
        assert!(replaced(&root, "cvpr/main.tex"));
        root.write("cvpr/main.pdf", "%PDF-1.5 theirs, longer");
        assert!(replaced(&root, "cvpr/main.tex"));
    }

    /// Building `arxiv/main.tex`, or a standalone figure, in between keeps
    /// the hash of what `cvpr/main.tex`'s build left.
    #[test]
    fn each_root_documents_pdf_is_remembered_across_other_builds() {
        let root = TempDir::new("shown-pdf");
        for document in ["cvpr/main.tex", "arxiv/main.tex", "figures/plot.tex"] {
            root.write(document, "\\documentclass{article}");
            root.write(&document.replace(".tex", ".pdf"), format!("%PDF-1.5 {document}"));
            settle(&root, document, true, BESIDE);
        }
        root.write("cvpr/main.pdf", "%PDF-1.5 a collaborator's");
        assert!(replaced(&root, "cvpr/main.tex"));
        assert!(!replaced(&root, "arxiv/main.tex"));
        assert!(!replaced(&root, "figures/plot.tex"));

        // A document deleted since is forgotten at the next build.
        fs::remove_file(root.join("cvpr/main.tex")).unwrap();
        settle(&root, "arxiv/main.tex", true, BESIDE);
        assert!(!replaced(&root, "cvpr/main.tex"));
        assert!(built_pdf_digest(&root, "cvpr/main.tex").is_none());
    }

    /// The supplement built after the paper keeps the paper's copy, so a
    /// paper build that writes no PDF still gets its own back, map included.
    #[test]
    fn each_root_document_keeps_its_own_copy() {
        let root = TempDir::new("shown-pdf");
        root.write("main.tex", "\\documentclass{article}");
        root.write("supplement/SI.tex", "\\documentclass{article}");
        root.write("main.pdf", "%PDF-1.5 main");
        root.write("main.synctex.gz", "main map");
        settle(&root, "main.tex", true, BESIDE);
        root.write("supplement/SI.pdf", "%PDF-1.5 SI");
        settle(&root, "supplement/SI.tex", true, BESIDE);
        let read = |path: &Path| fs::read_to_string(path).unwrap();
        assert_eq!(read(&kept(&root, "main.tex").unwrap()), "%PDF-1.5 main");
        assert_eq!(read(&kept(&root, "supplement/SI.tex").unwrap()), "%PDF-1.5 SI");

        fs::remove_file(root.join("main.pdf")).unwrap();
        fs::remove_file(root.join("main.synctex.gz")).unwrap();
        assert!(settle(&root, "main.tex", false, BESIDE));
        assert_eq!(read(&root.join("main.pdf")), "%PDF-1.5 main");
        assert_eq!(read(&root.join("main.synctex.gz")), "main map");

        // A PDF kept without a map comes back without one, never with a
        // stale map left beside it.
        fs::remove_file(root.join("supplement/SI.pdf")).unwrap();
        root.write("supplement/SI.synctex", "older map");
        assert!(settle(&root, "supplement/SI.tex", false, BESIDE));
        assert!(!root.join("supplement/SI.synctex").exists());

        // A rebuild that drops its map drops the kept one too.
        settle(&root, "main.tex", true, BESIDE);
        root.write("main.pdf", "%PDF-1.5 main, no map");
        fs::remove_file(root.join("main.synctex.gz")).unwrap();
        settle(&root, "main.tex", true, BESIDE);
        let copy = kept(&root, "main.tex").unwrap();
        assert!(!copy.with_extension("synctex.gz").exists());
    }

    #[test]
    fn a_deleted_documents_copy_goes_and_only_tex_names_are_read() {
        let root = TempDir::new("shown-pdf");
        for document in ["main.tex", "SI.tex"] {
            root.write(document, "\\documentclass{article}");
            root.write(&document.replace(".tex", ".pdf"), "%PDF-1.5");
            root.write(&document.replace(".tex", ".synctex.gz"), "map");
            settle(&root, document, true, BESIDE);
        }
        fs::remove_file(root.join("SI.tex")).unwrap();
        settle(&root, "main.tex", true, BESIDE);
        assert!(kept(&root, "SI.tex").is_none());
        assert!(!root.join(DIRECTORY).join("SI.synctex.gz").exists());
        assert!(kept(&root, "main.tex").is_some());
        for refused in ["main.pdf", "../main.tex", "/main.tex", ""] {
            assert!(kept(&root, refused).is_none(), "{refused}");
        }
    }

    /// With the hidden build folder the map lives there: it is kept from
    /// there, and a build that writes no PDF gets it back there.
    #[test]
    fn the_hidden_folders_map_is_kept_and_put_back_there() {
        let root = TempDir::new("shown-pdf-hidden");
        root.write("paper/main.tex", "\\documentclass{article}");
        root.write("paper/main.pdf", "%PDF-1.5 first");
        root.write(".research/build/paper/main.synctex.gz", "first map");
        assert!(!settle(&root, "paper/main.tex", true, AuxFiles::Hidden));

        fs::remove_file(root.join("paper/main.pdf")).unwrap();
        fs::remove_file(root.join(".research/build/paper/main.synctex.gz")).unwrap();
        // A map left beside the PDF from before the switch is not this build's.
        root.write("paper/main.synctex.gz", "stale map");
        assert!(settle(&root, "paper/main.tex", false, AuxFiles::Hidden));
        let read = |path: &str| fs::read_to_string(root.join(path)).unwrap();
        assert_eq!(read("paper/main.pdf"), "%PDF-1.5 first");
        assert_eq!(read(".research/build/paper/main.synctex.gz"), "first map");
        assert!(!root.join("paper/main.synctex.gz").exists());
    }
}
