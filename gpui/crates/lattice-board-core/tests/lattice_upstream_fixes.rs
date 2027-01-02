// Lattice's tests of the fixes the board core takes from quiet.md.

use lattice_board_core::board::app_state::AppState;
use lattice_board_core::board::clipboard::{
    PasteContent, PasteOpts, add_elements_from_paste_or_library, parse_clipboard,
    restore_pasted_elements, route_paste,
};
use lattice_board_core::board::color::Rgba;
use lattice_board_core::board::display::{Paint, text_run};
use lattice_board_core::board::encode::{
    decode_png_metadata, decode_svg_base64_payload, encode_png_metadata, encode_svg_base64_payload,
};
use lattice_board_core::board::image::{get_mime_type, normalize_file_mime_type};
use lattice_board_core::board::restore::restore_files;
use lattice_board_core::board::scene::Scene;
use lattice_board_core::board::types::TextAlign;
use lattice_board_core::whiteboard::Board;

const FIXTURE: &str = include_str!("fixtures/board/all-elements.excalidraw");

#[test]
fn fix_a_file_with_a_byte_order_mark_opens() {
    let board = Board::from_file(&format!("\u{feff}{FIXTURE}")).expect("with a BOM");
    assert_eq!(board, Board::from_file(FIXTURE).unwrap());
    assert!(
        Board::from_file("\u{feff}\n")
            .expect("a BOM alone")
            .elements
            .is_empty()
    );
    let pasted = parse_clipboard(Some(&format!("\u{feff}\n{FIXTURE}")), None, false);
    assert!(pasted.elements.is_some(), "pasted with a BOM");
}

#[test]
fn fix_big_integers_in_custom_data_are_kept() {
    let file = r#"{"type":"excalidraw","elements":[{"id":"r","type":"rectangle","width":40,"height":20,"customData":{"id":18446744073709551615}}]}"#;
    let saved = Board::from_file(file).unwrap().file_json();
    let board = Board::from_file(&saved).unwrap();
    let data = board.elements[0].custom_data.as_ref().expect("customData");
    assert_eq!(data["id"].as_u64(), Some(u64::MAX), "{saved}");
}

#[test]
fn fix_upper_case_extensions_are_known() {
    assert_eq!(get_mime_type("IMG_0001.PNG"), "image/png");
    assert_eq!(
        normalize_file_mime_type("Plan.EXCALIDRAW", "", b"{}"),
        "application/vnd.excalidraw+json"
    );
}

#[test]
fn fix_an_svg_with_wrapped_lines_is_read() {
    let svg = format!("<svg>{}</svg>", encode_svg_base64_payload(FIXTURE));
    let start = svg.find("<!-- payload-start -->").unwrap() + "<!-- payload-start -->".len();
    let end = svg.find("<!-- payload-end -->").unwrap();
    // an editor that wraps long lines at 76 characters
    let wrapped: Vec<&str> = svg.as_bytes()[start..end]
        .chunks(76)
        .map(|c| std::str::from_utf8(c).unwrap())
        .collect();
    let svg = format!("{}{}{}", &svg[..start], wrapped.join("\n"), &svg[end..]);
    assert_eq!(decode_svg_base64_payload(&svg).expect("wrapped"), FIXTURE);
}

fn crc(bytes: &[u8]) -> u32 {
    let mut c = !0u32;
    for &byte in bytes {
        c ^= u32::from(byte);
        for _ in 0..8 {
            c = if c & 1 == 1 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    !c
}

#[test]
fn fix_a_png_with_another_text_chunk_first_is_read() {
    // a 1x1 PNG
    let pixel: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6,
        0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240,
        31, 0, 5, 0, 1, 255, 137, 153, 61, 29, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    let scene = encode_png_metadata(pixel, FIXTURE).unwrap();
    // what image optimizers and macOS write, ahead of the board's chunk
    let body = b"tEXtSoftware\0Adobe ImageReady";
    let mut png = scene[..33].to_vec();
    png.extend((body.len() as u32 - 4).to_be_bytes());
    png.extend(body);
    png.extend(crc(body).to_be_bytes());
    png.extend(&scene[33..]);
    assert_eq!(decode_png_metadata(&png).expect("the board"), FIXTURE);
}

#[test]
fn fix_a_locked_selection_survives_a_save() {
    let file = r##"{"type":"excalidraw","elements":[{"id":"r","type":"rectangle","width":40,"height":20,"locked":true,"groupIds":["g"]}],"appState":{"lockedMultiSelections":{"g":true},"gridSize":20,"viewBackgroundColor":"#ffffff"}}"##;
    let saved = Board::from_file(file).unwrap().file_json();
    let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(
        saved["appState"]["lockedMultiSelections"],
        serde_json::json!({"g": true})
    );
}

#[test]
fn fix_a_pasted_picture_with_a_used_id_stays_itself() {
    let scene = |data: &str, id: &str| {
        format!(
            r#"{{"type":"excalidraw/clipboard","elements":[{{"id":"{id}","type":"image","fileId":"file","status":"saved","width":20,"height":20}}],"files":{{"file":{{"id":"file","mimeType":"image/png","dataURL":"data:image/png;base64,{data}"}}}}}}"#
        )
    };
    let first = scene("Zmlyc3Q=", "a").replace("excalidraw/clipboard", "excalidraw");
    let board = Board::from_file(&first).unwrap();
    let (mut elements, mut files) = (Scene::new(board.elements.clone()), board.files.clone());
    let data = parse_clipboard(Some(&scene("c2Vjb25k", "b")), None, false);
    let PasteContent::Elements {
        elements: pasted,
        files: pasted_files,
        ..
    } = route_paste(&data, &[], false)
    else {
        panic!("not elements")
    };
    let pasted_files = pasted_files.as_ref().map(|f| restore_files(Some(f)));
    let result = add_elements_from_paste_or_library(
        &mut elements,
        &mut files,
        &restore_pasted_elements(&pasted),
        pasted_files.as_ref(),
        &AppState::default(),
        &PasteOpts {
            scene_point: [100., 100.],
            grid_size: None,
            retain_seed: false,
            preserve_frame_children_order: true,
            top_layer_frame: None,
            whole: false,
            measure: &lattice_board_core::board::text_measure::TestMeasure,
            hooks: &lattice_board_core::board::binding::NO_BINDING_HOOKS,
        },
    )
    .expect("pasted");
    let element = elements.get_element(&result.duplicated[0]).unwrap();
    let key = element.image().unwrap().file_id.clone().unwrap();
    assert_eq!(
        files[&key].data_url.as_deref(),
        Some("data:image/png;base64,c2Vjb25k"),
        "the pasted picture shows the one already here"
    );
}

#[test]
fn fix_right_to_left_text_ends_at_its_anchor() {
    let run = text_run(
        "مرحبا",
        200.,
        5,
        20.,
        1.25,
        TextAlign::Left,
        Paint::Color(Rgba::rgb(0, 0, 0)),
    );
    assert!(run.rtl);
    assert_eq!(run.lines[0].x, 200.);
}
