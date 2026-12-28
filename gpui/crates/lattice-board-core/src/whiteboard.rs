// Adapted from quiet.md's `crates/core/src/whiteboard.rs`
// (https://github.com/s1dashu/quiet-md, MIT License, Copyright (c) 2026
// s1dashu), a port of Excalidraw's file format
// (https://github.com/excalidraw/excalidraw @ 3a317b5, MIT License, Copyright
// (c) 2020 Excalidraw). See THIRD_PARTY_NOTICES.md.

//! A `.excalidraw` file: reading goes through `board::restore`, writing
//! through `board::json`; deleted elements are left out, as upstream's
//! export does.

use crate::board::json::serialize_as_json;
use crate::board::mutate::bump_version;
use crate::board::restore::{ExportedAppState, RestoreOpts, load_file};
use crate::board::types::{Element, FileData};
use std::collections::BTreeMap;

/// What the `.excalidraw` files Lattice writes say made them (`source`), as
/// the Tauri app's Excalidraw writes them.
pub const FILE_SOURCE: &str = "https://excalidraw.com";

/// `updated` is left out too: an element written without one is stamped on
/// every read.
fn same_but_for_version(a: &Element, b: &Element) -> bool {
    let mut b = b.clone();
    b.version = a.version;
    b.version_nonce = a.version_nonce;
    b.updated = a.updated;
    *a == b
}

/// A text element holds its words twice: `text` as drawn (wrapped) and
/// `originalText`, which the text editor opens. A program that rewrote only
/// `text` would lose its words at the next edit here.
fn follow_rewritten_text(base: &Element, file: &mut Element) {
    let (Some(was), Some(now)) = (base.text(), file.text_mut()) else {
        return;
    };
    if now.text != was.text && now.original_text == was.original_text {
        now.original_text = now.text.clone();
    }
}

/// One scene: its non-deleted elements in z-order, its files, and what a
/// file keeps of the app state (canvas color, grid).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Board {
    pub elements: Vec<Element>,
    pub files: BTreeMap<String, FileData>,
    pub app: ExportedAppState,
}

impl Board {
    /// A `.excalidraw` file's text; an empty file is an empty board.
    pub fn from_file(json: &str) -> Result<Board, String> {
        if json.trim().is_empty() {
            return Ok(Board::default());
        }
        let d = load_file(json, &RestoreOpts::load())?;
        Ok(Board {
            elements: d.elements.into_iter().filter(|e| !e.is_deleted).collect(),
            files: d.files,
            app: d.app_state,
        })
    }

    /// The official JSON, as a file holds it.
    pub fn file_json(&self) -> String {
        serialize_as_json(&self.elements, &self.app, &self.files, FILE_SOURCE) + "\n"
    }

    /// The board as it is in a file that changed outside (disk, git,
    /// Overleaf), merged with what is open: `base` is the file as the open
    /// board last read or wrote it, `local` the open board's elements
    /// (deleted ones included). An element the open board hasn't changed
    /// since `base` is the file's: a program rewriting the JSON usually
    /// leaves `version` as it was. For one changed here too, Excalidraw's
    /// `reconcileElements` keeps the later version (the lower
    /// `versionNonce` on a tie). `remote`'s versions are moved to match
    /// what is kept, so it serves as the next `base`. A file leaves deleted
    /// elements out, so an element the outside change dropped is deleted
    /// here when the open board hadn't changed it since `base`, and one the
    /// open board added since `base` stays. The order is by fractional
    /// index, as upstream orders a reconciled scene.
    pub fn reconcile(local: &[Element], base: &Board, remote: &mut Board) -> Vec<Element> {
        use rustc_hash::{FxHashMap, FxHashSet};
        let in_base: FxHashMap<&str, &Element> =
            base.elements.iter().map(|e| (e.id.as_str(), e)).collect();
        let mut remote_ids: FxHashSet<String> = FxHashSet::default();
        let local_by_id: FxHashMap<&str, &Element> =
            local.iter().map(|e| (e.id.as_str(), e)).collect();
        let mut out: Vec<Element> = Vec::with_capacity(remote.elements.len() + local.len());
        // Deleted elements are in no file, so one deleted here and missing
        // from `base` has nothing left to write.
        let unsaved = |l: &Element| match in_base.get(l.id.as_str()) {
            Some(b) => (b.version, b.version_nonce) != (l.version, l.version_nonce),
            None => !l.is_deleted,
        };
        for r in &mut remote.elements {
            remote_ids.insert(r.id.clone());
            let Some(&l) = local_by_id.get(r.id.as_str()) else {
                out.push(r.clone());
                continue;
            };
            if unsaved(l) {
                if l.version > r.version
                    || (l.version == r.version && l.version_nonce <= r.version_nonce)
                {
                    out.push(l.clone());
                } else {
                    out.push(r.clone());
                }
            } else if same_but_for_version(l, r) {
                r.version = l.version;
                r.version_nonce = l.version_nonce;
                out.push(l.clone());
            } else {
                if let Some(b) = in_base.get(r.id.as_str()) {
                    follow_rewritten_text(b, r);
                }
                // The paint caches and the undo store only see a change
                // whose version rose.
                if r.version <= l.version {
                    bump_version(r, Some(l.version));
                }
                out.push(r.clone());
            }
        }
        for l in local {
            if remote_ids.contains(&l.id) || l.is_deleted || !unsaved(l) {
                continue;
            }
            out.push(l.clone());
        }
        crate::board::fractional_index::order_by_fractional_index(&mut out);
        out
    }

    /// Changes whenever an element does (`getSceneVersion` plus the count).
    pub fn version(&self) -> u64 {
        self.elements
            .iter()
            .fold(self.elements.len() as u64, |n, e| {
                n.wrapping_mul(31)
                    .wrapping_add(e.version as u64 ^ e.version_nonce as u64)
            })
    }
}
