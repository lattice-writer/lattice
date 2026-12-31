// Copied from quiet.md (https://github.com/s1dashu/quiet-md), a Rust port of
// Excalidraw (https://github.com/excalidraw/excalidraw @ 3a317b5), for
// Lattice's native whiteboard. quiet.md: MIT License, Copyright (c) 2026
// s1dashu. Excalidraw: MIT License, Copyright (c) 2020 Excalidraw. See
// THIRD_PARTY_NOTICES.md.

//! SVG export checks over the fixture scene.

// A test writes its own scratch files, not a project's.
#![allow(clippy::disallowed_methods)]

use super::*;

const FIXTURE: &str = include_str!("../fixtures/board/all-elements.excalidraw");

fn attr(svg: &str, name: &str) -> String {
    let i = svg.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
    svg[i..i + svg[i..].find('"').unwrap()].to_string()
}

#[test]
fn svg_export_smoke() {
    let scene = load_file(FIXTURE, &RestoreOpts::load()).unwrap();
    let opts = SvgExportOpts {
        background: scene.app_state.view_background_color.clone(),
        ..Default::default()
    };
    let svg = export_to_svg(&scene.elements, &scene.files, &TestMeasure, &opts);
    // well-formed: tags balance
    let mut stack: Vec<String> = vec![];
    let mut rest = svg.as_str();
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        if rest.starts_with("!--") {
            rest = &rest[rest.find("-->").unwrap() + 3..];
            continue;
        }
        let end = rest.find('>').unwrap();
        let tag = &rest[..end];
        if let Some(name) = tag.strip_prefix('/') {
            assert_eq!(stack.pop().as_deref(), Some(name), "unbalanced at {tag}");
        } else if !tag.ends_with('/') {
            stack.push(tag.split([' ', '>']).next().unwrap().to_string());
        }
        rest = &rest[end + 1..];
    }
    assert!(stack.is_empty(), "unclosed {stack:?}");
    // viewBox: common bounds of the root elements and frame labels, padded
    let map = scene.elements.clone();
    let roots: Vec<&Element> = scene
        .elements
        .iter()
        .filter(|e| {
            !e.is_deleted
                && !e
                    .container_id()
                    .is_some_and(|c| map.iter().any(|m| m.id == c))
        })
        .collect();
    let mut b = get_common_bounds(roots.iter().copied(), &map);
    for f in scene.elements.iter().filter(|e| e.is_frame_like()) {
        let (_, [x, y, w, h]) = frame_label(f, &TestMeasure);
        b = [b[0].min(x), b[1].min(y), b[2].max(x + w), b[3].max(y + h)];
    }
    let vb: Vec<f64> = attr(&svg, "viewBox")
        .split(' ')
        .map(|v| v.parse().unwrap())
        .collect();
    assert_eq!(vb[..2], [0., 0.]);
    close(vb[2], b[2] - b[0] + 20., 6);
    close(vb[3], b[3] - b[1] + 20., 6);
    // one transformed group per visible element
    let visible = scene.elements.iter().filter(|e| !e.is_deleted).count();
    assert_eq!(svg.matches("<g transform=\"translate(").count(), visible);
    assert!(svg.contains(r##"fill="#f8f9fa""##));
    assert!(svg.contains("<text "));
    assert!(svg.contains("clip-path=\"url(#clip-frame1)\""));
}

/// Writes the fixture's SVG (and a PNG via `qlmanage` when available) to
/// `$TMPDIR/board-geometry/` for looking at.
#[test]
#[ignore]
fn write_fixture_svg() {
    let scene = load_file(FIXTURE, &RestoreOpts::load()).unwrap();
    let opts = SvgExportOpts {
        background: scene.app_state.view_background_color.clone(),
        ..Default::default()
    };
    let mut els = scene.elements.clone();
    // extra shapes the fixture lacks
    let extra = [
        new_element(
            ElementType::Diamond,
            ElementOpts {
                roundness: round(),
                background_color: "#ffc9c9".into(),
                fill_style: FillStyle::Zigzag,
                ..opts_at(420., 650., 160., 110.)
            },
        ),
        new_element(
            ElementType::Diamond,
            ElementOpts {
                background_color: "#d0bfff".into(),
                fill_style: FillStyle::Hachure,
                stroke_style: StrokeStyle::Dashed,
                ..opts_at(620., 650., 120., 90.)
            },
        ),
        new_linear_element(
            ElementOpts {
                roundness: round(),
                stroke_width: 4.,
                ..opts_at(420., 820., 0., 0.)
            },
            vec![[0., 0.], [80., -60.], [160., 20.], [260., -30.]],
            None,
        ),
        new_arrow_element(
            ElementOpts {
                roundness: round(),
                ..opts_at(800., 650., 0., 0.)
            },
            vec![[0., 0.], [60., 100.], [150., 60.]],
            Some(Arrowhead::CircleOutline),
            Some(Arrowhead::DiamondOutline),
            false,
            None,
        ),
        new_arrow_element(
            opts_at(800., 820., 0., 0.),
            vec![[0., 0.], [80., 0.], [80., 80.], [160., 80.]],
            Some(Arrowhead::CardinalityOneOrMany),
            Some(Arrowhead::CardinalityZeroOrMany),
            true,
            None,
        ),
    ];
    els.extend(extra);
    let svg = export_to_svg(&els, &scene.files, &TestMeasure, &opts);
    let dir = std::env::temp_dir().join("board-geometry");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("all-elements.svg");
    std::fs::write(&path, &svg).unwrap();
    let _ = std::process::Command::new("qlmanage")
        .args(["-t", "-s", "1400", "-o"])
        .arg(&dir)
        .arg(&path)
        .output();
    eprintln!("wrote {}", path.display());
}

fn opts_at(x: f64, y: f64, w: f64, h: f64) -> ElementOpts {
    ElementOpts {
        stroke_color: "#1e1e1e".into(),
        roughness: 0.,
        ..opts(x, y, w, h)
    }
}
