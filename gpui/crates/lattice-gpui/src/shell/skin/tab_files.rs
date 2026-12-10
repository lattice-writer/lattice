//! The file rows a tab's menu offers after its own items: the copies the
//! Tauri app's document tab menu has (`withTabItems`,
//! `src/trellis/trellis-document-tabs.tsx`), and for a PDF's tab Show in
//! Finder as well — the writer's way to the file itself, which a document's
//! tab menu, in this app and in the Tauri app, does not offer.
//!
//! A document's tab names the file it edits. A PDF tab names no file of the
//! project — a PDF is a build's output, beside its document or, for a
//! document another tab shows, this copy's kept copy under the build folder
//! — so its rows act on the path the viewer actually loaded, the real one and
//! never a tidier one made up for the menu. Until a build has left a PDF
//! there, the rows are drawn off, with the reason, so the menu says what
//! revealing it will do rather than opening Finder on nothing.

use std::path::{Path, PathBuf};

use gpui::ClipboardItem;
use lattice_i18n::{t, tr};
use lattice_ui::{
    Icon,
    components::{Menu, MenuAction},
};

use crate::file_tree::menu::REVEAL_LABEL;

/// One file action a tab's menu offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FileAction {
    ShowInFinder,
    CopyPath,
    CopyRelativePath,
}

/// A row of a tab's menu, before it is a menu item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    pub action: FileAction,
    pub label: String,
    /// What the row acts on: the file's path for Show in Finder and Copy
    /// path, the project-relative path for Copy relative path. `None` while
    /// there is no file to act on, and the row is off.
    pub target: Option<String>,
    /// Why the row is off, under the pointer.
    pub reason: Option<String>,
}

impl Row {
    fn icon(&self) -> Icon {
        match self.action {
            FileAction::ShowInFinder => Icon::FOLDER_OPEN,
            FileAction::CopyPath | FileAction::CopyRelativePath => Icon::COPY,
        }
    }
}

/// The rows for the file a tab shows: `source` is that file's real path
/// (a PDF's build output included), `root` the project folder its relative
/// path is taken from. With no file yet, `missing` says why, and every row is
/// off. `reveal` adds Show in Finder, which a PDF's tab has and a document's
/// does not: the Tauri app's document tab menu is its two copies.
pub(crate) fn rows(
    source: Option<&Path>,
    root: Option<&Path>,
    missing: Option<&str>,
    reveal: bool,
) -> Vec<Row> {
    let absolute = source.map(|path| dunce::simplified(path).to_string_lossy().into_owned());
    // The path as the project names it, `/`-separated as a document's key is
    // (what an `\input` spells), whichever folder holds the PDF. A file from
    // outside the project has no relative path, and copies as it is spelled,
    // as the Tauri app copies a document the project does not hold.
    let relative = absolute.as_ref().map(|absolute| {
        source
            .zip(root)
            .and_then(|(path, root)| path.strip_prefix(root).ok())
            .map(|inside| {
                inside
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .unwrap_or_else(|| absolute.clone())
    });
    let actions = if reveal {
        vec![
            FileAction::ShowInFinder,
            FileAction::CopyPath,
            FileAction::CopyRelativePath,
        ]
    } else {
        vec![FileAction::CopyPath, FileAction::CopyRelativePath]
    };
    actions
        .into_iter()
        .map(|action| Row {
            action,
            label: label(action),
            target: match (action, &absolute) {
                (FileAction::CopyRelativePath, Some(_)) => relative.clone(),
                (_, Some(absolute)) => Some(absolute.clone()),
                (_, None) => None,
            },
            reason: absolute
                .is_none()
                .then(|| missing.map(str::to_string))
                .flatten(),
        })
        .collect()
}

/// The row's words in the interface's language.
fn label(action: FileAction) -> String {
    match action {
        // The system's file manager, as the Project tree's menu names it.
        FileAction::ShowInFinder => tr(REVEAL_LABEL).to_string(),
        FileAction::CopyPath => t!("Copy path").to_string(),
        FileAction::CopyRelativePath => t!("Copy relative path").to_string(),
    }
}

/// The path a document's key names, inside `root`, or as the key spells it
/// with no project open. A key spells its folders with `/`; joining them one
/// at a time puts the platform's own separator between every part, so a
/// Windows project copies `C:\p\chapters\intro.tex` as the Tauri app does,
/// not a path that mixes `\` and `/`.
pub(crate) fn document_path(key: &str, root: Option<&Path>) -> PathBuf {
    root.map_or_else(
        || PathBuf::from(key),
        |root| {
            key.split('/')
                .fold(root.to_path_buf(), |path, part| path.join(part))
        },
    )
}

/// `menu` with `rows` after a separator, each item running its action.
pub(crate) fn add(menu: Menu, rows: &[Row]) -> Menu {
    if rows.is_empty() {
        return menu;
    }
    let mut menu = menu.separator();
    for row in rows {
        let Some(target) = row.target.clone() else {
            menu = menu.item(
                MenuAction::new(row.label.clone(), |_, _| {})
                    .icon(row.icon())
                    .disabled(true)
                    .tooltip(row.reason.clone().unwrap_or_default()),
            );
            continue;
        };
        menu = menu.item(match row.action {
            FileAction::ShowInFinder => {
                let path = PathBuf::from(&target);
                MenuAction::new(row.label.clone(), move |_, cx| {
                    crate::opener::reveal(&path, cx)
                })
                .icon(row.icon())
            }
            FileAction::CopyPath | FileAction::CopyRelativePath => {
                copy_item(row.label.clone(), target)
            }
        });
    }
    menu
}

/// A menu item that puts `text` on the clipboard and says so.
pub(crate) fn copy_item(label: String, text: String) -> MenuAction {
    MenuAction::new(label, move |_, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        crate::notices::copied(t!("Path copied"), cx);
    })
    .icon(Icon::COPY)
}

#[cfg(test)]
mod tests {
    use super::*;

    // The reveal row's words on each system, spelled out rather than read
    // from `REVEAL_LABEL`, so a row that named another system's file manager
    // would fail here.
    #[cfg(target_os = "macos")]
    const REVEAL: &str = "Show in Finder";
    #[cfg(target_os = "windows")]
    const REVEAL: &str = "Show in Explorer";
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    const REVEAL: &str = "Show in file manager";

    fn labels(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|row| row.label.as_str()).collect()
    }

    fn target(rows: &[Row], action: FileAction) -> Option<String> {
        rows.iter()
            .find(|row| row.action == action)
            .and_then(|row| row.target.clone())
    }

    #[cfg(not(windows))]
    #[test]
    fn a_document_tab_offers_the_copies_the_tauri_tab_menu_has() {
        let path = document_path("chapters/intro.tex", Some(Path::new("/p")));
        let rows = rows(Some(&path), Some(Path::new("/p")), None, false);
        assert_eq!(labels(&rows), ["Copy path", "Copy relative path"]);
        assert_eq!(
            target(&rows, FileAction::CopyPath).as_deref(),
            Some("/p/chapters/intro.tex")
        );
        assert_eq!(
            target(&rows, FileAction::CopyRelativePath).as_deref(),
            Some("chapters/intro.tex")
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_windows_document_tab_copies_its_path_with_backslashes() {
        // The absolute path takes the platform's separators; the relative
        // one spells the key as written.
        let path = document_path("chapters/intro.tex", Some(Path::new(r"C:\p")));
        let rows = rows(Some(&path), Some(Path::new(r"C:\p")), None, false);
        assert_eq!(
            target(&rows, FileAction::CopyPath).as_deref(),
            Some(r"C:\p\chapters\intro.tex")
        );
        assert_eq!(
            target(&rows, FileAction::CopyRelativePath).as_deref(),
            Some("chapters/intro.tex")
        );
    }

    #[test]
    fn a_document_outside_the_project_copies_itself_both_ways() {
        // A view of a file the project does not hold copies it as it is
        // spelled, and keeps both rows on rather than losing one.
        let rows = rows(
            Some(Path::new("/elsewhere/notes.tex")),
            Some(Path::new("/p")),
            None,
            false,
        );
        assert_eq!(labels(&rows), ["Copy path", "Copy relative path"]);
        assert!(
            rows.iter()
                .all(|row| row.target.is_some() && row.reason.is_none())
        );
        assert_eq!(
            target(&rows, FileAction::CopyRelativePath).as_deref(),
            Some("/elsewhere/notes.tex")
        );
    }

    #[test]
    fn a_pdfs_tab_offers_the_path_the_build_left() {
        // The kept copy a root document's tab shows is not beside its
        // document: its rows name that file, under the build folder.
        let rows = rows(
            Some(Path::new("/p/.research/build/supplementary/supp.pdf")),
            Some(Path::new("/p")),
            None,
            true,
        );
        assert_eq!(labels(&rows), [REVEAL, "Copy path", "Copy relative path"]);
        assert_eq!(
            target(&rows, FileAction::ShowInFinder).as_deref(),
            Some("/p/.research/build/supplementary/supp.pdf")
        );
        assert_eq!(
            target(&rows, FileAction::CopyRelativePath).as_deref(),
            Some(".research/build/supplementary/supp.pdf")
        );
    }

    #[test]
    fn a_pdf_tab_before_its_first_build_says_why_it_cannot_reveal_one() {
        let rows = rows(None, Some(Path::new("/p")), Some("No PDF yet"), true);
        assert_eq!(labels(&rows), [REVEAL, "Copy path", "Copy relative path"]);
        for row in &rows {
            assert_eq!(row.target, None);
            assert_eq!(row.reason.as_deref(), Some("No PDF yet"));
        }
    }
}
