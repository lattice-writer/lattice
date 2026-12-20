//! The page labels of a document PDFium has just opened.

use pdfium_render::prelude::*;

use super::PageLabels;

/// The labels of every page, read by index: PDFium answers from the
/// catalog's number tree and loads no page.
pub(super) fn read_labels(pdfium: &Pdfium, document: &PdfDocument) -> PageLabels {
    let bindings = pdfium.bindings();
    let handle = bindings.get_handle_from_document(document);
    let raw = (0..document.pages().len() as usize)
        .map(|index| {
            // The first call asks for the length in bytes, terminator
            // included; zero means the page has no label.
            let length =
                unsafe { bindings.FPDF_GetPageLabel(handle, index as _, std::ptr::null_mut(), 0) };
            if length < 2 {
                return None;
            }
            let mut buffer = vec![0u8; length as usize];
            let written = unsafe {
                bindings.FPDF_GetPageLabel(handle, index as _, buffer.as_mut_ptr().cast(), length)
            };
            // UTF-16LE with a terminating NUL.
            let units: Vec<u16> = buffer[..(written as usize).min(buffer.len())]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .take_while(|unit| *unit != 0)
                .collect();
            Some(String::from_utf16_lossy(&units))
        })
        .collect();
    PageLabels::new(raw)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assemble, engine};

    // Page labels are read by index at open, as hyperref writes them: front
    // matter in roman numerals, then the body from 1.
    #[test]
    fn page_labels_come_from_the_catalog_at_open() {
        let engine = engine();
        let pages = |labels: &str| {
            assemble(&[
                format!("<< /Type /Catalog /Pages 2 0 R {labels} >>"),
                "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 >>".to_string(),
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] >>".to_string(),
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] >>".to_string(),
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] >>".to_string(),
            ])
        };
        let open = |pdf: Vec<u8>| {
            let doc = engine.new_document();
            let info = futures::executor::block_on(engine.open(doc, pdf))
                .unwrap()
                .unwrap();
            engine.close(doc);
            info
        };
        let labelled = open(pages(
            "/PageLabels << /Nums [0 << /S /r >> 2 << /S /D /St 1 >>] >>",
        ));
        let names: Vec<String> = (0..3).map(|page| labelled.labels.name(page)).collect();
        assert_eq!(names, ["i", "ii", "1"]);
        assert_eq!(labelled.labels.resolve("ii", 3), Some(1));
        assert!(open(pages("")).labels.is_empty());
    }
}
