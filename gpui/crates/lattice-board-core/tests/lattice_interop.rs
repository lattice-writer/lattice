// Lattice's half of the round trip with Excalidraw 0.18.1. The other half,
// src/editor/board/board-core-interop.test.ts, reads the files this one checks
// the core writes, and writes the files this one reads back.

use lattice_board_core::whiteboard::Board;
use serde_json::Value;
use std::path::PathBuf;

/// Boards of this repository, from the crate's folder.
const BOARDS: [(&str, &str); 3] = [
    (
        "all-elements",
        "tests/fixtures/board/all-elements.excalidraw",
    ),
    (
        "excalidraw-com",
        "tests/fixtures/board/excalidraw-com.excalidraw",
    ),
    (
        "tutorial",
        "../../../src-tauri/templates/tutorial/attention-map.excalidraw",
    ),
];

fn path(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(relative)
}

fn read(relative: &str) -> String {
    std::fs::read_to_string(path(relative))
        .unwrap_or_else(|e| panic!("{relative}: {e}"))
        .replace("\r\n", "\n")
}

#[test]
fn the_core_writes_the_files_excalidraw_is_tested_with() {
    let mut stale = vec![];
    for (name, source) in BOARDS {
        let written = Board::from_file(&read(source)).unwrap().file_json();
        let kept = format!("tests/fixtures/interop/{name}.lattice.excalidraw");
        let same = path(&kept).exists()
            && serde_json::from_str::<Value>(&read(&kept)).unwrap()
                == serde_json::from_str::<Value>(&written).unwrap();
        if !same {
            println!("BEGIN {kept}\n{written}\nEND {kept}");
            stale.push(kept);
        }
    }
    assert!(
        stale.is_empty(),
        "the core writes something else: {stale:?}"
    );
}

#[test]
fn the_core_reads_what_excalidraw_writes() {
    for (name, source) in BOARDS {
        let source: Value = serde_json::from_str(&read(source)).unwrap();
        let theirs = format!("tests/fixtures/interop/{name}.excalidraw-com.excalidraw");
        let board = Board::from_file(&read(&theirs)).unwrap();
        let saved: Value = serde_json::from_str(&board.file_json()).unwrap();
        for element in source["elements"].as_array().unwrap() {
            // Excalidraw 0.18.1 has no sticky notes and drops them
            if element["type"] == "stickynote" || element["isDeleted"] == true {
                continue;
            }
            let id = element["id"].as_str().unwrap();
            let kept = saved["elements"]
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["id"] == id)
                .unwrap_or_else(|| panic!("{name}: {id} is gone"));
            for key in ["type", "customData", "customFlag", "fileId", "text"] {
                if !element[key].is_null() {
                    assert_eq!(kept[key], element[key], "{name}: {id} {key}");
                }
            }
        }
        for (id, file) in source["files"].as_object().into_iter().flatten() {
            assert_eq!(&saved["files"][id], file, "{name}: file {id}");
        }
    }
}
