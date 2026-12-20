use pdfium_render::prelude::*;

use super::page_space::PageSpace;

/// Where a page's images are, so the dark filter can leave photos alone.
/// Each is `[left, top, right, bottom]` in points from the top-left corner
/// of the page as shown.
pub(super) type ImageBounds = [f32; 4];

/// Form XObjects nest; a document that nests them deeper than this (or in a
/// loop) gets the images found by then.
const MAX_FORM_DEPTH: usize = 8;

/// The bounds of every image object on `page`, those inside form XObjects
/// included: PDFium reports a form's children in the form's own space, so
/// each is carried out through the matrices of the forms around it.
pub(super) fn image_bounds(page: &PdfPage) -> Vec<ImageBounds> {
    let space = PageSpace::of(page);
    let mut found = Vec::new();
    collect(page.objects().iter(), &mut Vec::new(), space, &mut found);
    found
}

fn collect<'a>(
    objects: PdfPageObjectsIterator<'a>,
    forms: &mut Vec<PdfMatrix>,
    space: PageSpace,
    found: &mut Vec<ImageBounds>,
) {
    for object in objects {
        if let Some(image) = object.as_image_object() {
            if let Ok(quad) = image.bounds() {
                found.push(to_view(&quad, forms, space));
            }
        } else if let Some(form) = object.as_x_object_form_object()
            && forms.len() < MAX_FORM_DEPTH
            && let Ok(matrix) = form.matrix()
        {
            forms.push(matrix);
            collect(form.iter(), forms, space, found);
            forms.pop();
        }
    }
}

fn to_view(quad: &PdfQuadPoints, forms: &[PdfMatrix], space: PageSpace) -> ImageBounds {
    let corners = [
        (quad.x1(), quad.y1()),
        (quad.x2(), quad.y2()),
        (quad.x3(), quad.y3()),
        (quad.x4(), quad.y4()),
    ];
    let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for (mut x, mut y) in corners {
        // Innermost form first: each matrix takes a point into its parent.
        for matrix in forms.iter().rev() {
            (x, y) = matrix.apply_to_points(x, y);
        }
        let (u, v) = space.to_view(x.value, y.value);
        bounds = [
            bounds[0].min(u),
            bounds[1].min(v),
            bounds[2].max(u),
            bounds[3].max(v),
        ];
    }
    bounds
}
