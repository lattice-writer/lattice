use super::*;

#[test]
fn a_hex_colour_literal_gives_a_swatch() {
    let source = "#let palette = (\n  bg-paper: rgb(\"#FFFFFF\"),\n  brand: rgb(\"#1d293d\"),\n)\n";
    let offsets: Vec<usize> = colour_swatches(source).iter().map(|(at, _)| *at).collect();
    assert_eq!(offsets, vec![29, 54]);
}

#[test]
fn a_hex_colour_without_its_hash_gives_a_swatch() {
    // Typst's `rgb` takes the hex string "optionally with a leading hash".
    let source = "#let accent = rgb(\"d4572a\")\n";
    let swatches = colour_swatches(source);
    assert_eq!(swatches.len(), 1);
    assert_eq!(swatches[0].0, 14);
    let gpui::Rgba { r, g, b, a } = swatches[0].1.to_rgb();
    let channels = [r, g, b, a].map(|channel| (channel * 255.).round() as u8);
    assert_eq!(channels, [0xd4, 0x57, 0x2a, 0xff]);
}

#[test]
fn a_colour_written_another_way_gives_no_swatch() {
    let source = "rgb(255, 0, 0)\n#text(fill: red)[x]\n";
    assert!(colour_swatches(source).is_empty());
}

#[test]
fn a_hex_colour_in_a_comment_or_in_prose_gives_no_swatch() {
    let source =
        "// rgb(\"#FF0000\")\nWrite rgb(\"#00FF00\") for green.\n#let c = rgb(\"#0000FF\")\n";
    let offsets: Vec<usize> = colour_swatches(source).iter().map(|(at, _)| *at).collect();
    assert_eq!(offsets, vec![59]);
}
