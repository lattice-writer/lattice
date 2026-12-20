use super::tests::{assemble, engine};
use super::{PixelRect, RenderRequest};

/// A 100 × 100 pt page with, in 40 pt squares: a red picture inside a
/// form XObject at (10, 10) (the form placed by the page's `cm`), and
/// the same picture inside a form that places itself with its `/Matrix`
/// at (50, 10); a white picture at (10, 50) standing for a chart on its
/// paper; and a red picture 100 pt across, as big as the page, at (0, 0)
/// under all of them.
fn pictures_pdf() -> Vec<u8> {
    let stream = |dict: &str, body: &str| {
        format!(
            "<< {dict} /Length {} >>\nstream\n{body}\nendstream",
            body.len() + 1
        )
    };
    let image = |hex: &str| {
        stream(
            "/Type /XObject /Subtype /Image /Width 2 /Height 2 /ColorSpace /DeviceRGB \
             /BitsPerComponent 8 /Filter /ASCIIHexDecode",
            hex,
        )
    };
    let red = "c83232 c83232 c83232 c83232>";
    let white = "ffffff ffffff ffffff ffffff>";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R /Resources << \
         /XObject << /Big 5 0 R /Placed 6 0 R /Matrixed 7 0 R /Chart 8 0 R >> >> >>"
            .to_string(),
        stream(
            "",
            "q 100 0 0 100 0 0 cm /Big Do Q q 1 0 0 1 10 10 cm /Placed Do Q /Matrixed Do \
             q 40 0 0 40 10 50 cm /Chart Do Q",
        ),
        image(red),
        stream(
            "/Type /XObject /Subtype /Form /BBox [0 0 100 100] /Resources << /XObject << \
             /Pic 5 0 R >> >>",
            "q 40 0 0 40 0 0 cm /Pic Do Q",
        ),
        stream(
            "/Type /XObject /Subtype /Form /BBox [0 0 100 100] /Matrix [1 0 0 1 50 10] \
             /Resources << /XObject << /Pic 5 0 R >> >>",
            "q 40 0 0 40 0 0 cm /Pic Do Q",
        ),
        image(white),
    ];
    assemble(&objects)
}

// Dark pages keep a picture's colours (even inside a form XObject, which
// the form's own `/Matrix` or the page's `cm` placed), while a picture
// that is only paper, and a scan as big as the page, turn dark with it.
#[test]
fn dark_pages_keep_photos_and_darken_paper_and_page_sized_scans() {
    let engine = engine();
    let doc = engine.new_document();
    let info = futures::executor::block_on(engine.open(doc, pictures_pdf()))
        .unwrap()
        .unwrap();
    let draw = |dark: bool, region: Option<PixelRect>| {
        let rendered = futures::executor::block_on(engine.render(RenderRequest {
            doc,
            generation: info.generation,
            page: 0,
            width_px: 100,
            region,
            dark,
            cancel: Default::default(),
        }))
        .unwrap()
        .unwrap();
        let size = rendered.image.size(0);
        (
            size.width.0 as u32,
            rendered.image.as_bytes(0).unwrap().to_vec(),
        )
    };
    let at = |(width, bytes): &(u32, Vec<u8>), x: u32, y: u32| -> [u8; 4] {
        let ix = ((y * width + x) * 4) as usize;
        bytes[ix..ix + 4].try_into().unwrap()
    };
    let red = [0x32, 0x32, 0xc8, 255];
    let dark_page = [0x24, 0x24, 0x24, 255];
    // The page is 100 px across, so a point is a pixel; y runs down.
    let tile = PixelRect {
        x: 0,
        y: 0,
        w: 100,
        h: 100,
    };
    for region in [None, Some(tile)] {
        let light = draw(false, region);
        assert_eq!(at(&light, 30, 60), red);
        let dark = draw(true, region);
        // Placed by the page's `cm`, then by the form's `/Matrix`.
        assert_eq!(at(&dark, 30, 70), red, "{region:?}");
        assert_eq!(at(&dark, 70, 70), red, "{region:?}");
        // A white picture, and the page's own ground, are paper.
        assert_eq!(at(&dark, 30, 30), dark_page, "{region:?}");
        // The page-sized red picture, where nothing is over it, is
        // turned by the filter like the page.
        let [r, g, b] = super::super::dark::filter([200. / 255., 50. / 255., 50. / 255.])
            .map(|c| (c * 255.).round() as u8);
        assert_eq!(at(&dark, 95, 95), [b, g, r, 255], "{region:?}");
    }
    // A tile holding only part of a picture finds it by its place on
    // the page, not the tile's.
    let right = draw(
        true,
        Some(PixelRect {
            x: 60,
            y: 60,
            w: 40,
            h: 40,
        }),
    );
    assert_eq!(at(&right, 10, 10), red);
    engine.close(doc);
}
