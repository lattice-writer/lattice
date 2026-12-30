//! One formula's TeX, from whatever the page's math program left behind.

use super::{ancestors, element_text, has_class, mathml, named};
use scraper::ElementRef;

/// Every element that is one whole formula, however it was drawn.
pub(super) fn is_math(e: &ElementRef) -> bool {
    named(e, &["math", "d-math", "mjx-container"])
        || (e.value().name() == "script" && is_math_script(e))
        || has_class(
            e,
            &[
                "katex-display",
                "katex",
                "MathJax",
                "MathJax_Display",
                "MathJax_SVG",
                "mwe-math-element",
                // Substack keeps a formula as its TeX until a script draws it.
                "latex-rendered",
            ],
        )
        || (e.value().name() == "img"
            && has_class(
                e,
                &["latex", "mwe-math-fallback-image-inline", "mwe-math-fallback-image-display"],
            ))
}

/// The `<script type="math/tex">` MathJax 2 keeps a formula's source in.
fn is_math_script(e: &ElementRef) -> bool {
    e.attr("type").is_some_and(|t| t.starts_with("math/"))
}

/// MathJax 2 leaves its drawing beside the script that holds the TeX, so the
/// drawing is not read a second time.
pub(super) fn is_drawn_beside_source(e: &ElementRef) -> bool {
    e.value().name() != "script"
        && has_class(e, &["MathJax", "MathJax_Display", "MathJax_SVG", "MathJax_Preview"])
        && e.next_siblings()
            .filter_map(ElementRef::wrap)
            .take(2)
            .any(|sibling| sibling.value().name() == "script")
}

pub(super) struct Formula {
    pub(super) tex: String,
    pub(super) display: bool,
}

fn is_display(e: &ElementRef) -> bool {
    has_class(
        e,
        &[
            "katex-display",
            "MathJax_Display",
            "MJXc-display",
            "latex-rendered",
            "mwe-math-element-block",
        ],
    ) || e.attr("display").is_some_and(|d| d == "block" || d == "true")
        || (e.value().name() == "d-math" && e.attr("block").is_some())
        || e.attr("type").is_some_and(|t| t.contains("mode=display"))
        || e.descendent_elements()
            .any(|x| x.attr("display") == Some("block") || has_class(&x, &["katex-display"]))
        || ancestors(e).take(2).any(|a| {
            has_class(&a, &["katex-display", "MathJax_Display"])
                || (a.value().name() == "d-math" && a.attr("block").is_some())
        })
}

/// Wikipedia's page HTML keeps a formula's TeX only in the template data
/// its editor reads.
fn wikitext_source(e: &ElementRef) -> Option<String> {
    let data = e.descendent_elements().find_map(|x| x.attr("data-mw"))?;
    let data: serde_json::Value = serde_json::from_str(data).ok()?;
    (data["name"] == "math").then(|| data["body"]["extsrc"].as_str().map(str::to_string))?
}

/// The author's own TeX, in the order the places it can survive are to be
/// trusted; written back from the drawing only when nothing else is left.
pub(super) fn formula(e: ElementRef) -> Option<Formula> {
    let name = e.value().name();
    let inside = |test: &dyn Fn(&ElementRef) -> bool| e.descendent_elements().find(|x| test(x));
    let mathml_root = || inside(&|x| x.value().name() == "math");
    let tex = inside(&|x| {
        x.value().name() == "annotation" && x.attr("encoding").is_some_and(|c| c.contains("tex"))
    })
    .map(element_text)
    .or_else(|| wikitext_source(&e))
    .or_else(|| (name == "script").then(|| element_text(e)))
    .or_else(|| {
        inside(&|x| x.value().name() == "mjx-math")
            .and_then(|m| m.attr("data-latex"))
            .map(str::to_string)
    })
    .or_else(|| {
        ["data-latex", "data-tex", "data-expr"].iter().find_map(|a| e.attr(a)).map(str::to_string)
    })
    .or_else(|| {
        // Some pages put the TeX in `alttext`, or as `<math>`'s own text.
        let math = mathml_root()?;
        let own: String =
            math.children().filter_map(|c| c.value().as_text().map(|t| t.to_string())).collect();
        math.attr("alttext").map(str::to_string).or_else(|| (!own.trim().is_empty()).then_some(own))
    })
    .or_else(|| (name == "d-math" && e.child_elements().next().is_none()).then(|| element_text(e)))
    .or_else(|| (name == "img").then(|| e.attr("alt").unwrap_or("").to_string()))
    .or_else(|| has_class(&e, &["latex-rendered"]).then(|| element_text(e)))
    .or_else(|| (name == "math").then(|| mathml::from_tree(e)))
    .or_else(|| mathml_root().map(mathml::from_tree))
    .or_else(|| inside(&|x| x.attr("data-mml-node") == Some("math")).map(mathml::from_tree))
    .or_else(|| inside(&|x| has_class(x, &["katex-html"])).map(mathml::from_layout))?;
    let tex = tex.trim().to_string();
    (!tex.is_empty()).then(|| Formula { tex, display: is_display(&e) })
}
