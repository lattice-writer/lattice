//! What a file link in an Agent reply does. Both apps ask here, so they agree
//! on the one thing that matters for safety: a link written by a model never
//! runs a program. The system's default app gets only the document types
//! below; anything else it could not show in Lattice is only selected in the
//! file manager.

use std::path::{Component, Path, PathBuf};

use serde::Serialize;

use super::tree::{is_html_path, is_supported_asset, starts_as_text};

/// An allowlist, because the default app of a script, installer, shortcut or
/// macro-enabled workbook may execute it, and no list of those is complete.
const DOCUMENTS: &[&str] = &[
    "bib", "bmp", "csv", "djvu", "doc", "docx", "epub", "gif", "heic", "jpeg", "jpg", "key",
    "markdown", "md", "numbers", "odp", "ods", "odt", "pages", "pdf", "png", "ppt", "pptx", "rtf",
    "rtfd", "tex", "tif", "tiff", "tsv", "txt", "webp", "xls", "xlsx",
];

/// Documents that macOS keeps as a folder.
const PACKAGES: &[&str] = &["key", "numbers", "pages", "rtfd"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum LinkedFile {
    /// Lattice shows it: `path` is relative to the project, or absolute for a
    /// PDF kept outside it.
    Lattice {
        path: String,
    },
    /// The system's default app opens it.
    Open {
        path: PathBuf,
    },
    /// It is only selected in the file manager.
    Reveal {
        path: PathBuf,
    },
    Missing,
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extensions.contains(&extension.to_ascii_lowercase().as_str()))
}

fn slashed(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Resolve `link`, a project-relative or absolute path, and say what a click
/// on it does.
pub fn linked_file(root: &Path, link: &str) -> LinkedFile {
    let link = Path::new(link);
    if link.as_os_str().is_empty() || link.components().any(|part| part == Component::ParentDir) {
        return LinkedFile::Missing;
    }
    let target = root.join(link);
    // The real file decides what may be opened: `notes.txt` can be a link to
    // a program.
    let Ok(real) = target.canonicalize() else {
        return LinkedFile::Missing;
    };
    let real_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    // Lexically inside keeps a linked folder of the project in Lattice; really
    // inside covers a root spelled two ways, such as /tmp and /private/tmp.
    let inside =
        target.strip_prefix(root).or_else(|_| real.strip_prefix(&real_root)).ok().map(slashed);
    let document = has_extension(&target, DOCUMENTS) && has_extension(&real, DOCUMENTS);
    if real.is_dir() {
        return match inside {
            _ if document && has_extension(&real, PACKAGES) => LinkedFile::Open { path: target },
            Some(path) => LinkedFile::Lattice { path },
            None => LinkedFile::Reveal { path: target },
        };
    }
    match inside {
        Some(path)
            if is_supported_asset(&target)
                || is_html_path(&target)
                || starts_as_text(&real).unwrap_or(false) =>
        {
            LinkedFile::Lattice { path }
        }
        // The viewer reads a PDF from anywhere and runs nothing in it.
        None if has_extension(&target, &["pdf"]) => LinkedFile::Lattice { path: slashed(&target) },
        _ if document => LinkedFile::Open { path: target },
        _ => LinkedFile::Reveal { path: target },
    }
}

#[cfg(test)]
mod tests {
    //! The ask: every link from the Agent does something visible, documents
    //! Lattice cannot show open in the system's default app, and programs and
    //! unknown types are only shown in the file manager.

    use super::*;
    use crate::test_support::TempDir;
    use std::fs;

    /// The start of every .docx, .xlsx and .pages file.
    const ZIP: &[u8] = b"PK\x03\x04\x14\x00\x06\x00";
    /// The start of a Mach-O program.
    const MACH_O: &[u8] = b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01";

    fn write(folder: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let path = folder.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }

    fn lattice(path: &str) -> LinkedFile {
        LinkedFile::Lattice { path: path.to_string() }
    }

    #[test]
    fn project_files_stay_in_lattice_unless_it_cannot_show_them() {
        let temp = TempDir::new("linked-file-project");
        let root = temp.join("paper");
        for (name, bytes) in [
            ("main.tex", &b"\\documentclass{article}\n"[..]),
            ("chapters/intro.tex", b"\\section{Introduction}\n"),
            ("run.sh", b"#!/bin/sh\necho build\n"),
            ("figures/plot.png", b"\x89PNG\r\n\x1a\n"),
        ] {
            write(&root, name, bytes);
            assert_eq!(linked_file(&root, name), lattice(name), "{name}");
        }
        assert_eq!(linked_file(&root, "chapters"), lattice("chapters"));
        let main = root.join("main.tex");
        assert_eq!(linked_file(&root, main.to_str().unwrap()), lattice("main.tex"));

        let form = write(&root, "中期考核登记表-v4.docx", ZIP);
        assert_eq!(linked_file(&root, "中期考核登记表-v4.docx"), LinkedFile::Open { path: form });
        for name in ["tool", "setup.exe", "figures.zip", "budget.xlsm"] {
            let path = write(&root, name, MACH_O);
            assert_eq!(linked_file(&root, name), LinkedFile::Reveal { path }, "{name}");
        }
    }

    #[test]
    fn outside_the_project_only_documents_are_opened() {
        let temp = TempDir::new("linked-file-outside");
        let root = temp.join("paper");
        fs::create_dir_all(&root).unwrap();
        let outside = temp.join("outside");
        let link = |path: &Path| linked_file(&root, path.to_str().unwrap());

        for (name, bytes) in [("report final.docx", ZIP), ("notes.tex", b"notes".as_slice())] {
            let path = write(&outside, name, bytes);
            assert_eq!(link(&path), LinkedFile::Open { path: path.clone() }, "{name}");
        }
        let pdf = write(&outside, "preview.pdf", b"%PDF-1.7\n");
        assert_eq!(link(&pdf), lattice(&slashed(&pdf)));
        for name in ["run.command", "install.sh", "plot.py", "page.html", "Makefile", "a.exe"] {
            let path = write(&outside, name, b"#!/bin/sh\n");
            assert_eq!(link(&path), LinkedFile::Reveal { path: path.clone() }, "{name}");
        }
        let app = outside.join("Tool.app");
        fs::create_dir_all(app.join("Contents")).unwrap();
        assert_eq!(link(&app), LinkedFile::Reveal { path: app.clone() });
        let pages = outside.join("Letter.pages");
        fs::create_dir_all(&pages).unwrap();
        assert_eq!(link(&pages), LinkedFile::Open { path: pages.clone() });
        assert_eq!(link(&outside), LinkedFile::Reveal { path: outside.clone() });
    }

    #[cfg(unix)]
    #[test]
    fn a_document_name_that_links_to_a_program_is_only_shown() {
        let temp = TempDir::new("linked-file-disguise");
        let root = temp.join("paper");
        fs::create_dir_all(&root).unwrap();
        let program = write(&temp.join("outside"), "run.command", b"#!/bin/sh\n");
        let disguise = temp.join("outside/report.docx");
        std::os::unix::fs::symlink(&program, &disguise).unwrap();
        assert_eq!(
            linked_file(&root, disguise.to_str().unwrap()),
            LinkedFile::Reveal { path: disguise }
        );
    }

    /// The rule that keeps a model's link from running anything, over every
    /// pairing of a clicked name with the name of what it leads to.
    #[test]
    fn only_a_document_is_ever_handed_to_the_default_app() {
        const DOCUMENTS: &[&str] = &["pdf", "docx", "XLSX", "tex", "pages", "key"];
        const OTHERS: &[&str] = &[
            "", "app", "command", "sh", "exe", "lnk", "jar", "py", "html", "zip", "dmg", "docm",
            "xlsm",
        ];
        const PACKAGES: &[&str] = &["pages", "key"];
        const PROGRAMS: [&[u8]; 2] = [MACH_O, b"#!/bin/sh\necho ran\n"];
        /// What a name leads to: its own name, where it is, and whether it is
        /// a folder.
        type Real = (&'static str, PathBuf, bool);

        let temp = TempDir::new("linked-file-rule");
        let root = temp.join("paper");
        let places = [root.join("files"), temp.join("outside")];
        let names = || DOCUMENTS.iter().chain(OTHERS).copied();
        let file_name = |stem: String, extension: &str| match extension {
            "" => stem,
            _ => format!("{stem}.{extension}"),
        };

        let mut reals: Vec<Real> = Vec::new();
        for (place, folder) in places.iter().enumerate() {
            for (index, name) in names().enumerate() {
                for (kind, program) in PROGRAMS.iter().enumerate() {
                    let stem = format!("file-{place}-{index}-{kind}");
                    reals.push((name, write(folder, &file_name(stem, name), program), false));
                }
                let path = folder.join(file_name(format!("folder-{place}-{index}"), name));
                fs::create_dir_all(&path).unwrap();
                reals.push((name, path, true));
            }
        }

        let mut opened = 0;
        let mut click = |clicked: &str, link: &Path, (real, _, is_folder): &Real| {
            let answer = linked_file(&root, link.to_str().unwrap());
            if matches!(answer, LinkedFile::Open { .. }) {
                opened += 1;
                assert!(
                    DOCUMENTS.contains(&clicked) && DOCUMENTS.contains(real),
                    "{link:?} leads to a .{real} and was opened"
                );
                assert!(!is_folder || PACKAGES.contains(real), "folder {link:?} was opened");
            }
        };
        for real in &reals {
            click(real.0, &real.1, real);
        }
        // Windows needs a privilege to make a symbolic link.
        #[cfg(unix)]
        for (place, folder) in places.iter().enumerate() {
            for (index, clicked) in names().enumerate() {
                for (number, real) in reals.iter().enumerate() {
                    let stem = format!("link-{place}-{index}-{number}");
                    let link = folder.join(file_name(stem, clicked));
                    std::os::unix::fs::symlink(&real.1, &link).unwrap();
                    click(clicked, &link, real);
                }
            }
        }
        assert!(opened > 0, "no case reached the default app");
    }

    #[test]
    fn a_link_to_nothing_is_reported() {
        let temp = TempDir::new("linked-file-missing");
        let root = temp.join("paper");
        fs::create_dir_all(&root).unwrap();
        write(&temp.join("outside"), "a.docx", ZIP);
        for link in ["missing.tex", "/nowhere/missing.pdf", "", "../outside/a.docx"] {
            assert_eq!(linked_file(&root, link), LinkedFile::Missing, "{link}");
        }
    }
}
