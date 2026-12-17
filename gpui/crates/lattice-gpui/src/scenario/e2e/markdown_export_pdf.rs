//! Export PDF… on a Markdown file (`editor_panel/export_pdf.rs`): the page
//! lays a copy of the document out for paper (`structured/markdown/print.rs`,
//! `gpui/islands/markdown/print.tsx`) and WebKit prints it to the file
//! (`Island::print_pdf`). The file holds what a writer sends a PDF for: two
//! images beside it in the project, a table, display maths and a Mermaid
//! diagram. The save panel is the one step it skips (`export_pdf_to`).
//!
//! - in a light window and in a dark one, the export writes a PDF of pages
//!   that carries both images, and says where it saved it;
//! - a heading prints on the page of the figure under it, though the figure
//!   does not fit under it on the page before (WebKit breaks after a heading
//!   whatever `break-after` says, `print-keep.ts`);
//! - the dark window's PDF is laid out as the light one's, page for page, on
//!   light paper: nothing on it is dark where the light one's is blank, as
//!   the window's dark canvas would be past the print's last line;
//! - once saved, the page takes its print copy down.
//!
//! With `LATTICE_E2E_SHOTS` set, both PDFs are kept in that folder for a
//! reviewer to read.

#![cfg(target_os = "macos")]

use std::{
    cell::Cell,
    collections::BTreeSet,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use anyhow::Result;
use gpui::{AsyncApp, Entity};
use lattice_ui::{Appearance, LatticeTheme};
use lattice_webview::Island;
use lopdf::{Dictionary, Document, Object, ObjectId};
use serde_json::{Value, json};

use super::{Run, Steps};
use crate::{
    editor_panel::EditorPanel,
    pdf::{DocId, PdfEngine, RenderRequest},
};

/// Figure 2 of "Attention Is All You Need", as the tutorial project ships it.
const SCALED: &[u8] = include_bytes!(
    "../../../../../../src-tauri/templates/tutorial/figures/scaled-dot-product-attention.png"
);
const MULTI_HEAD: &[u8] = include_bytes!(
    "../../../../../../src-tauri/templates/tutorial/figures/multi-head-attention.png"
);

const FIGURES: [(&str, &[u8]); 2] = [
    ("e2e-export-scaled.png", SCALED),
    ("e2e-export-multi-head.png", MULTI_HEAD),
];

/// The heading over the last figure, which ends a page with the figure too
/// tall to fit under it there.
const LAST_HEADING: &str = "Multi-head attention";

/// The results are Table 2 of the same paper.
const NOTES: &str = "# Attention, on paper

This note goes to a reader who has only the PDF, so its figures travel inside it.

## Scaled dot-product attention

![Scaled dot-product attention](figures/e2e-export-scaled.png)

The scores are scaled by the key size $d_k$ before the softmax:

$$
\\mathrm{Attention}(Q, K, V) = \\mathrm{softmax}\\left(\\frac{QK^\\top}{\\sqrt{d_k}}\\right)V
$$

## Results

| Model | BLEU EN-DE | BLEU EN-FR | Training cost (FLOPs) |
| --- | ---: | ---: | ---: |
| Transformer (base) | 27.3 | 38.1 | 3.3e18 |
| Transformer (big) | 28.4 | 41.8 | 2.3e19 |

In code, for one head:

```python
weights = torch.softmax(q @ k.transpose(-2, -1) / d_k ** 0.5, dim=-1)
out = weights @ v
```

> Self-attention takes its queries, keys and values from the same sequence.

- [x] Base model trained
- [ ] Big model trained

## How a draft moves

```mermaid
flowchart LR
  Draft --> Review --> Revise --> Submit
  Review -- accepted --> Submit
```

## Multi-head attention

![Multi-head attention](figures/e2e-export-multi-head.png)

Each head attends to its own projection of the queries, keys and values.
";

/// A PNG's size in pixels, from its header.
fn png_size(png: &[u8]) -> (i64, i64) {
    let number = |at: usize| i64::from(u32::from_be_bytes(png[at..at + 4].try_into().unwrap()));
    (number(16), number(20))
}

/// The pixel sizes of the images each page of the PDF at `path` draws,
/// through any form they nest; `None` when it is missing or no PDF.
fn page_images(path: &Path) -> Option<Vec<BTreeSet<(i64, i64)>>> {
    let document = Document::load(path).ok()?;
    let mut pages = Vec::new();
    for page in document.get_pages().values() {
        let mut images = BTreeSet::new();
        let mut seen = BTreeSet::new();
        // A page's resources are its own or inherited from the page tree.
        if let Ok((own, inherited)) = document.get_page_resources(*page) {
            let inherited = inherited
                .into_iter()
                .filter_map(|id| document.get_dictionary(id).ok());
            for resources in own.into_iter().chain(inherited) {
                collect_images(&document, resources, &mut images, &mut seen);
            }
        }
        let size = |id: &ObjectId| {
            let image = &document.get_object(*id).ok()?.as_stream().ok()?.dict;
            let number = |key: &[u8]| image.get(key).ok()?.as_i64().ok();
            Some((number(b"Width")?, number(b"Height")?))
        };
        pages.push(images.iter().filter_map(size).collect());
    }
    Some(pages)
}

/// A page of a PDF as PDFium draws it: its text and a BGRA image
/// `DRAWN_WIDTH` pixels across.
struct Drawn {
    text: String,
    pixels: Vec<u8>,
}

/// How wide the pages are drawn to be compared: a line of body text is about
/// 6 pixels tall.
const DRAWN_WIDTH: u32 = 300;

/// Each page of `pdf` as PDFium draws it; `None` when PDFium cannot.
async fn draw_pages(cx: &mut AsyncApp, pdf: &Path) -> Option<Vec<Drawn>> {
    let engine = cx.update(PdfEngine::global).ok()?;
    let bytes = std::fs::read(pdf).ok()?;
    let doc = engine.new_document();
    let pages = draw_document(&engine, doc, bytes).await;
    engine.close(doc);
    pages
}

async fn draw_document(engine: &PdfEngine, doc: DocId, bytes: Vec<u8>) -> Option<Vec<Drawn>> {
    let info = engine.open(doc, bytes).await.ok()?.ok()?;
    let mut pages = Vec::new();
    for page in 0..info.page_sizes.len() {
        let text = engine.text(doc, info.generation, page).await.ok()?.ok()?;
        let request = RenderRequest {
            doc,
            generation: info.generation,
            page,
            width_px: DRAWN_WIDTH,
            region: None,
            dark: false,
            cancel: Default::default(),
        };
        let image = engine.render(request).await.ok()?.ok()?.image;
        pages.push(Drawn {
            text: text.chars.iter().map(|char| char.ch).collect(),
            pixels: image.as_bytes(0)?.to_vec(),
        });
    }
    Some(pages)
}

/// Pixels drawn dark on `dark` where `light` is blank paper, both BGRA
/// images of one size.
fn dark_on_blank(light: &[u8], dark: &[u8]) -> usize {
    let (light, _) = light.as_chunks::<4>();
    let (dark, _) = dark.as_chunks::<4>();
    light
        .iter()
        .zip(dark)
        .filter(|(light, dark)| {
            light[..3].iter().all(|c| *c >= 230) && dark[..3].iter().all(|c| *c <= 100)
        })
        .count()
}

/// A page may hold one pixel `dark_on_blank` counts in this many. The two
/// prints are laid out alike in the same glyphs, so none should be: only a
/// code block's colours differ (the code theme's light ones in a light window,
/// Lattice's own in a dark one), and neither is blank. The dark canvas under
/// the last line was one in 130.
const DARK_ON_BLANK_PER: usize = 5_000;

fn dictionary<'a>(document: &'a Document, object: &'a Object) -> Option<&'a Dictionary> {
    match object {
        Object::Dictionary(dictionary) => Some(dictionary),
        Object::Reference(id) => match document.get_object(*id).ok()? {
            Object::Dictionary(dictionary) => Some(dictionary),
            Object::Stream(stream) => Some(&stream.dict),
            _ => None,
        },
        Object::Stream(stream) => Some(&stream.dict),
        _ => None,
    }
}

/// The image XObjects `resources` names, and those of the forms it names;
/// `seen` keeps a form drawn twice from being walked twice.
fn collect_images(
    document: &Document,
    resources: &Dictionary,
    images: &mut BTreeSet<ObjectId>,
    seen: &mut BTreeSet<ObjectId>,
) {
    let Some(objects) = resources
        .get(b"XObject")
        .ok()
        .and_then(|objects| dictionary(document, objects))
    else {
        return;
    };
    for (_, object) in objects.iter() {
        let Object::Reference(id) = object else {
            continue;
        };
        let Ok(Object::Stream(stream)) = document.get_object(*id) else {
            continue;
        };
        match stream.dict.get(b"Subtype").and_then(Object::as_name) {
            Ok(b"Image") => {
                images.insert(*id);
            }
            Ok(b"Form") if seen.insert(*id) => {
                if let Some(inner) = stream
                    .dict
                    .get(b"Resources")
                    .ok()
                    .and_then(|resources| dictionary(document, resources))
                {
                    collect_images(document, inner, images, seen);
                }
            }
            _ => {}
        }
    }
}

impl Run {
    async fn markdown_export_pdf(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        std::fs::create_dir_all(root.join("figures"))?;
        for (name, bytes) in FIGURES {
            std::fs::write(root.join("figures").join(name), bytes)?;
        }
        let path = root.join("e2e-export.md");
        std::fs::write(&path, NOTES)?;
        let panel = self.open(cx, &path, None)?;
        let drawn = self
            .wait_for(cx, Duration::from_secs(40), |_, cx| {
                panel
                    .read(cx)
                    .markdown_document()
                    .is_some_and(|document| document.read(cx).is_drawn())
            })
            .await;
        let island = cx.update(|cx| {
            panel
                .read(cx)
                .markdown_document()
                .and_then(|document| document.read(cx).island().cloned())
        });
        let out = tempfile::tempdir()?;
        match island.filter(|_| drawn) {
            Some(island) => {
                self.export_in_both_themes(cx, steps, &panel, &island, out.path())
                    .await?
            }
            None => {
                steps.check(
                    "Export PDF… on a Markdown file with images, a table, maths and a diagram writes a PDF of pages carrying both images, in a light window",
                    false,
                    json!({ "drawn": drawn }),
                );
            }
        }
        cx.update(|cx| LatticeTheme::set_appearance(Appearance::Light, cx));
        self.close_panel(cx, &panel).await?;
        std::fs::remove_file(&path).ok();
        for (name, _) in FIGURES {
            std::fs::remove_file(root.join("figures").join(name)).ok();
        }
        Ok(())
    }

    async fn export_in_both_themes(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        panel: &Entity<EditorPanel>,
        island: &Entity<Island>,
        out: &Path,
    ) -> Result<()> {
        let notices = cx.update(crate::notices::install);
        let figures: Vec<(i64, i64)> = FIGURES.iter().map(|(_, png)| png_size(png)).collect();
        let mut light_drawn: Option<Vec<Drawn>> = None;
        for (appearance, theme) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
            cx.update(|cx| LatticeTheme::set_appearance(appearance, cx));
            let page_theme = self.page_theme(cx, island, theme).await;
            cx.update(|cx| notices.update(cx, |stack, cx| stack.clear(cx)));
            let pdf = out.join(format!("e2e-export-{theme}.pdf"));
            let finished = self.export_to(cx, panel, pdf.clone()).await?;
            let images = page_images(&pdf).unwrap_or_default();
            let said: Vec<String> = cx.update(|cx| {
                notices
                    .read(cx)
                    .titles()
                    .into_iter()
                    .map(|title| title.to_string())
                    .collect()
            });
            let saved = said.contains(&format!("Saved to {}", pdf.display()));
            let drawn = images.iter().flatten().collect::<BTreeSet<_>>();
            steps.check(
                &format!(
                    "Export PDF… on a Markdown file with images, a table, maths and a diagram writes a PDF of pages carrying both images, in a {theme} window"
                ),
                finished
                    && saved
                    && page_theme == theme
                    && !images.is_empty()
                    && figures.iter().all(|figure| drawn.contains(figure)),
                json!({
                    "finished": finished,
                    "page_theme": page_theme,
                    "pages": images.len(),
                    "images_by_page": images,
                    "figures": figures,
                    "notices": said,
                }),
            );
            let pages = draw_pages(cx, &pdf).await.unwrap_or_default();
            // The page that draws the figure holds its heading's text. Which
            // pages hold that text says no more: WebKit leaves a heading that
            // starts a page on the page before too, clipped out of sight.
            let figure = png_size(MULTI_HEAD);
            let figure_page = images.iter().position(|on| on.contains(&figure));
            // PDFium reads the gap between two words as a space or as none.
            let words = |text: &str| text.split_whitespace().collect::<String>();
            let headed = figure_page
                .and_then(|page| pages.get(page))
                .is_some_and(|page| words(&page.text).contains(&words(LAST_HEADING)));
            steps.check(
                &format!(
                    "a Markdown PDF prints a heading on the page of the figure under it, in a {theme} window"
                ),
                headed,
                json!({ "figure_page": figure_page, "figure": figure, "images_by_page": images }),
            );
            match &light_drawn {
                None => light_drawn = Some(pages),
                Some(light) => {
                    let dark_on_blank: Vec<usize> = light
                        .iter()
                        .zip(&pages)
                        .map(|(light, dark)| dark_on_blank(&light.pixels, &dark.pixels))
                        .collect();
                    let most = light
                        .first()
                        .map_or(0, |page| page.pixels.len() / 4 / DARK_ON_BLANK_PER);
                    steps.check(
                        "a dark window's Markdown PDF is laid out as a light window's, page for page, on light paper",
                        !pages.is_empty()
                            && pages.len() == light.len()
                            && dark_on_blank.iter().all(|count| *count <= most),
                        json!({
                            "light_pages": light.len(),
                            "dark_pages": pages.len(),
                            "dark_on_blank_by_page": dark_on_blank,
                            "most": most,
                        }),
                    );
                }
            }
            if let Some(dir) = std::env::var_os("LATTICE_E2E_SHOTS") {
                std::fs::copy(
                    &pdf,
                    Path::new(&dir).join(format!("markdown-export-{theme}.pdf")),
                )
                .ok();
            }
        }
        let copy = self
            .evaluate(
                cx,
                island,
                "JSON.stringify(document.querySelector('.lx-md-print-root') !== null)",
            )
            .await;
        steps.check(
            "once the PDF is saved, the Markdown page takes its print copy down",
            copy == false,
            json!({ "copy_left": copy }),
        );
        Ok(())
    }

    /// Export the panel's file to `pdf` and wait for the export to end;
    /// false when it had not ended after two minutes.
    async fn export_to(
        &self,
        cx: &mut AsyncApp,
        panel: &Entity<EditorPanel>,
        pdf: PathBuf,
    ) -> Result<bool> {
        let task = self.with_window(cx, |_, window, cx| {
            panel.update(cx, |panel, cx| panel.export_pdf_to(pdf, window, cx))
        })?;
        let ended = Rc::new(Cell::new(false));
        cx.spawn({
            let ended = ended.clone();
            async move |_| {
                task.await;
                ended.set(true);
            }
        })
        .detach();
        Ok(self
            .wait_for(cx, Duration::from_secs(120), |_, _| ended.get())
            .await)
    }

    /// The theme the page wears once it has taken `wanted`, or what it
    /// wears after 2 s.
    async fn page_theme(&self, cx: &mut AsyncApp, island: &Entity<Island>, wanted: &str) -> Value {
        let mut theme = Value::Null;
        for _ in 0..40 {
            theme = self
                .evaluate(cx, island, "document.documentElement.dataset.theme")
                .await;
            if theme == wanted {
                break;
            }
            self.real_time(cx, Duration::from_millis(50), "page theme poll tick")
                .await;
        }
        theme
    }
}

/// This file's registration as the e2e module `markdown_export_pdf`
/// (`registry.rs`).
pub(super) const MODULE: super::registry::Module = super::registry::Module {
    after: super::registry::After::Repair,
    rank: 82,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-gpui/src/editor_panel/export_pdf.rs",
        "gpui/crates/lattice-gpui/src/structured/markdown/print.rs",
        "gpui/crates/lattice-webview/src/island/print.rs",
        "gpui/islands/markdown/print.tsx",
        "gpui/islands/markdown/print.css",
        "src/editor/markdown/engine/print-view.tsx",
        "src/editor/markdown/engine/print-view.css",
        "src/editor/markdown/engine/print-drawn.ts",
        "src/editor/markdown/engine/print-keep.ts",
    ],
    run: |run, cx, steps, fixture| Box::pin(run.markdown_export_pdf(cx, steps, &fixture.root)),
};
