//! What the editor's cards draw their previews with
//! (`lattice_editor::latex::previews`): KaTeX's picture of an equation, from
//! the math island's page ([`math_page`], macOS), and a figure, read as the
//! Tauri app's `read_project_asset` and `referenceAssetPreviewDataUrl` read
//! it:
//!
//! - a PNG, JPEG, WebP or SVG is shown as it is;
//! - a PDF shows its first page, at most 720px wide, as PDF.js draws it
//!   there, through the PDF viewer's PDFium;
//! - any other format (EPS) has no preview, and a file that cannot be read
//!   (gone, larger than 50 MB) failed to load.
//!
//! The loader is the build chip's infinity loader (`InfinityLoader`).

#[cfg(target_os = "macos")]
mod math_page;

use std::{
    path::Path,
    rc::Rc,
    sync::{Arc, atomic::AtomicBool},
};

use gpui::{AnyElement, App, AppContext as _, ElementId, ImageFormat, ImageSource, Pixels, Task};
use lattice_editor::latex::previews::{self, Figure, MathPicture, MathRequest, PreviewHost};
use lattice_ui::ActiveLattice as _;

/// The largest figure read for a preview (`MAX_INLINE_ASSET_BYTES`).
const FIGURE_BYTES_MAX: u64 = 50 * 1024 * 1024;
/// A PDF figure's first page is drawn this wide (`referenceAssetPreviewDataUrl`
/// scales it to 720 CSS pixels, at most twice its own size).
const PDF_WIDTH: u32 = 720;

struct Host {
    #[cfg(target_os = "macos")]
    math: math_page::MathPage,
}

/// Draw the editor's card previews from now on.
pub fn install(cx: &mut App) {
    let host = Host {
        #[cfg(target_os = "macos")]
        math: math_page::MathPage::start(cx),
    };
    previews::install(Rc::new(host), cx);
}

/// What a figure is, by its extension (`asset_mime_type`).
enum Kind {
    Image(ImageFormat),
    Pdf,
    Other,
}

fn kind_of(path: &Path) -> Kind {
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_ascii_lowercase());
    match extension.as_deref() {
        Some("png") => Kind::Image(ImageFormat::Png),
        Some("jpg" | "jpeg") => Kind::Image(ImageFormat::Jpeg),
        Some("webp") => Kind::Image(ImageFormat::Webp),
        Some("svg") => Kind::Image(ImageFormat::Svg),
        Some("pdf") => Kind::Pdf,
        _ => Kind::Other,
    }
}

fn read_figure(path: &Path) -> Option<Vec<u8>> {
    let size = std::fs::metadata(path).ok()?.len();
    (size <= FIGURE_BYTES_MAX)
        .then(|| std::fs::read(path).ok())
        .flatten()
}

impl PreviewHost for Host {
    fn math(
        &self,
        request: &MathRequest,
        cx: &mut App,
    ) -> Task<anyhow::Result<Option<MathPicture>>> {
        #[cfg(target_os = "macos")]
        {
            let picture = self.math.picture(request.clone());
            cx.spawn(async move |_| {
                picture
                    .await
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("the math page stopped")))
            })
        }
        // Elsewhere the card keeps the equation's source.
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (request, cx);
            Task::ready(Ok(None))
        }
    }

    fn figure(&self, path: &Path, cx: &mut App) -> Task<Figure> {
        let path = path.to_path_buf();
        match kind_of(&path) {
            Kind::Other => Task::ready(if path.is_file() {
                Figure::Unavailable
            } else {
                Figure::Failed
            }),
            Kind::Image(format) => {
                let read = cx.background_spawn(async move { read_figure(&path) });
                cx.spawn(async move |_| match read.await {
                    Some(bytes) => Figure::Shown(ImageSource::Image(Arc::new(
                        gpui::Image::from_bytes(format, bytes),
                    ))),
                    None => Figure::Failed,
                })
            }
            Kind::Pdf => {
                let engine = crate::pdf::PdfEngine::global(cx).ok();
                cx.spawn(async move |cx| {
                    let Some(engine) = engine else {
                        return Figure::Failed;
                    };
                    match first_page(&engine, path, |_| PDF_WIDTH, cx).await {
                        Some(image) => Figure::Shown(ImageSource::Render(image)),
                        None => Figure::Failed,
                    }
                })
            }
        }
    }

    fn loader(&self, id: ElementId, size: Pixels, cx: &App) -> AnyElement {
        crate::build::chip_mark::infinity_loader(id, size, cx.palette())
    }
}

/// A PDF figure's first page, drawn `width(points)` pixels wide for a page
/// `points` wide.
async fn first_page(
    engine: &Arc<crate::pdf::PdfEngine>,
    path: std::path::PathBuf,
    width: impl FnOnce(f32) -> u32,
    cx: &mut gpui::AsyncApp,
) -> Option<Arc<gpui::RenderImage>> {
    first_page_with_points(engine, path, width, cx)
        .await
        .map(|(image, _)| image)
}

async fn first_page_with_points(
    engine: &Arc<crate::pdf::PdfEngine>,
    path: std::path::PathBuf,
    width: impl FnOnce(f32) -> u32,
    cx: &mut gpui::AsyncApp,
) -> Option<(Arc<gpui::RenderImage>, f32)> {
    let bytes = cx
        .background_executor()
        .spawn(async move { read_figure(&path) })
        .await?;
    let doc = engine.new_document();
    let drawn = async {
        let info = engine.open(doc, bytes).await.ok()?.ok()?;
        let (points, _) = *info.page_sizes.first()?;
        let page = engine
            .render(crate::pdf::RenderRequest {
                doc,
                generation: info.generation,
                page: 0,
                width_px: width(points),
                region: None,
                dark: false,
                cancel: Arc::new(AtomicBool::new(false)),
            })
            .await
            .ok()?
            .ok()?;
        Some((page.image, points))
    }
    .await;
    engine.close(doc);
    drawn
}

/// A PDF figure's first page as a PNG, with the page's width in points, which the visual page
/// sizes a figure's labels against: a PNG preview arrives at twice that
/// width, and the PDF a WKWebView page loads from a file URL reports no
/// intrinsic size at all, so the page cannot work the scale out itself.
pub async fn pdf_figure_preview(
    path: std::path::PathBuf,
    cx: &mut gpui::AsyncApp,
) -> Option<(Vec<u8>, f32)> {
    let engine = cx.update(|cx| crate::pdf::PdfEngine::global(cx).ok())?;
    let (image, points) = first_page_with_points(&engine, path, page_preview_width, cx).await?;
    let png = cx
        .background_executor()
        .spawn(async move { png_of_bgra(&image) })
        .await?;
    Some((png, points))
}

/// The first page's width in points, without drawing it.
pub async fn pdf_figure_points(path: std::path::PathBuf, cx: &mut gpui::AsyncApp) -> Option<f32> {
    let engine = cx.update(|cx| crate::pdf::PdfEngine::global(cx).ok())?;
    let bytes = cx
        .background_executor()
        .spawn(async move { read_figure(&path) })
        .await?;
    let doc = engine.new_document();
    let info = engine
        .open(doc, bytes)
        .await
        .ok()
        .and_then(|opened| opened.ok());
    engine.close(doc);
    info?.page_sizes.first().map(|(points, _)| *points)
}

fn page_preview_width(points: f32) -> u32 {
    ((points * 2.).floor() as u32).clamp(1, PDF_WIDTH)
}

/// PDFium's pages are BGRA (`render_page`); a PNG is RGBA.
fn png_of_bgra(image: &gpui::RenderImage) -> Option<Vec<u8>> {
    let size = image.size(0);
    let mut pixels = image.as_bytes(0)?.to_vec();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, pixels)?;
    let mut png = std::io::Cursor::new(Vec::new());
    buffer.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_preview_the_formats_the_tauri_app_previews() {
        assert!(matches!(
            kind_of(Path::new("figs/Plot.PNG")),
            Kind::Image(ImageFormat::Png)
        ));
        assert!(matches!(
            kind_of(Path::new("a.jpeg")),
            Kind::Image(ImageFormat::Jpeg)
        ));
        assert!(matches!(
            kind_of(Path::new("a.svg")),
            Kind::Image(ImageFormat::Svg)
        ));
        assert!(matches!(kind_of(Path::new("a.pdf")), Kind::Pdf));
        assert!(matches!(kind_of(Path::new("a.eps")), Kind::Other));
        assert!(matches!(kind_of(Path::new("a")), Kind::Other));
    }

    #[test]
    fn a_page_figure_is_drawn_at_twice_its_size_up_to_720_pixels() {
        assert_eq!(page_preview_width(120.), 240);
        assert_eq!(page_preview_width(200.4), 400);
        assert_eq!(page_preview_width(612.), PDF_WIDTH);
    }

    #[test]
    fn a_page_figure_reaches_the_page_as_a_png_in_its_own_colours() {
        let red_bgra = image::RgbaImage::from_raw(1, 1, vec![0, 0, 255, 255]).unwrap();
        let page = gpui::RenderImage::new(smallvec::smallvec![image::Frame::new(red_bgra)]);
        let png = png_of_bgra(&page).unwrap();
        let decoded = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(decoded.get_pixel(0, 0).0, [255, 0, 0, 255]);
    }
}
