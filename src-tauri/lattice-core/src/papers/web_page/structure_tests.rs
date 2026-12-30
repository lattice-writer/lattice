//! What surrounds the formulas, on markup taken from real pages: a reading of a
//! blog page keeps its sections, dates, pictures, notes, citations and tables.

use super::convert;

fn read(head: &str, body: &str) -> String {
    let html = format!("<html><head>{head}</head><body><article>{body}</article></body></html>");
    convert(&html, "https://example.org/post/", None).expect("an article").body
}

const FILLER: &str = "<p>By default, navigational breadcrumbs are displayed above the page title on each page that is nested deeper than one level in the sidebar navigation. Breadcrumbs make it easy to see where a page sits and to move back up the hierarchy without going through the sidebar.</p>";

/// quarto.org names a section after its heading; its words are the article's.
#[test]
fn a_section_named_after_its_heading_is_kept() {
    let section = format!(
        r#"<section id="navigation" class="level2"><h2 class="anchored" data-anchor-id="navigation">Navigation</h2><p>You can add a navigation bar to the top of a website.</p></section>{}"#,
        FILLER.repeat(12)
    );
    let body = read("", &section);
    assert!(body.contains("## Navigation\n\nYou can add a navigation bar"), "{body}");
}

#[test]
fn a_bylines_date_goes_and_a_sentences_date_stays() {
    let body = read(
        "",
        r#"<div><time datetime="2026-12-09">Dec 9, 2026</time></div><p>The recipe was first written down on <time datetime="2026-12-29">December 29</time> and has been revised since.</p>"#,
    );
    assert_eq!(
        body,
        "The recipe was first written down on December 29 and has been revised since.\n"
    );
}

/// wordpress.org/news/2023/08/wp20-a-heartfelt-thanks: a gallery of photos.
#[test]
fn every_picture_of_a_gallery_is_written() {
    let body = read(
        "",
        r#"<figure class="wp-block-gallery has-nested-images"><figure class="wp-block-image size-large"><img width="1024" height="768" src="https://i0.wp.com/wordpress.org/news/files/2023/07/Fz4aD6_XwAICdz-.jpeg?resize=1024%2C768&#038;ssl=1" alt="" /></figure><figure class="wp-block-image size-large"><img width="769" height="1024" src="https://i0.wp.com/wordpress.org/news/files/2023/07/fxhuvvbacaagn6c.webp?resize=769%2C1024&#038;ssl=1" alt="" /></figure><figure class="wp-block-image size-large"><img width="768" height="1024" src="https://i0.wp.com/wordpress.org/news/files/2023/07/fxhspnlaqainz1f.webp?resize=768%2C1024&#038;ssl=1" alt="" /></figure><figure class="wp-block-image size-large"><img width="1024" height="768" src="https://i0.wp.com/wordpress.org/news/files/2023/07/fxjpa3oamaaetri.webp?resize=1024%2C768&#038;ssl=1" alt="" /></figure><figure class="wp-block-image size-large"><img width="828" height="1024" src="https://i0.wp.com/wordpress.org/news/files/2023/07/fxjparaaqaa1iji.webp?resize=828%2C1024&#038;ssl=1" alt="" /></figure></figure>"#,
    );
    assert_eq!(body.matches("![](https://i0.wp.com/").count(), 5, "{body}");
}

/// mlg.eng.cam.ac.uk: a kramdown footnote and its list at the foot of the page.
#[test]
fn a_footnote_is_written_as_one_and_its_list_dropped() {
    let body = read(
        "",
        r##"<p>a simple application of the chain rule<sup id="fnref:chainrule" role="doc-noteref"><a href="#fn:chainrule" class="footnote" rel="footnote">1</a></sup>.</p><div class="footnotes" role="doc-endnotes"><ol><li id="fn:chainrule" role="doc-endnote"><p>The property implies it by the chain rule.&#160;<a href="#fnref:chainrule" class="reversefootnote" role="doc-backlink">&#8617;</a></p></li></ol></div>"##,
    );
    assert_eq!(
        body,
        "a simple application of the chain rule[^1].\n\n[^1]: The property implies it by the chain rule.\n"
    );
}

/// distill.pub/2021/gnn-intro: citations by key, records in the page.
#[test]
fn a_citation_links_to_a_numbered_reference() {
    let body = read(
        "",
        r#"<p>Graph kernels <d-cite key="graph-kernels"></d-cite> are older.</p><d-bibliography><script type="text/json">[["graph-kernels",{"author":"S.V.N. Vishwanathan and Nicol N. Schraudolph and Risi Kondor and Karsten M. Borgwardt","title":"Graph Kernels","journal":"Journal of Machine Learning Research","year":"2010","url":"http://jmlr.org/papers/v11/vishwanathan10a.html"}]]</script></d-bibliography>"#,
    );
    assert!(body.contains("Graph kernels [[1](#ref-1)] are older."), "{body}");
    assert!(
        body.contains("1. <a id=\"ref-1\"></a>S.V.N. Vishwanathan, Nicol N. Schraudolph, Risi Kondor and Karsten M. Borgwardt. [Graph Kernels](http://jmlr.org/papers/v11/vishwanathan10a.html). *Journal of Machine Learning Research*. 2010."),
        "{body}"
    );
}

/// A table from worldmodel research pages: header row, linked cell, two lines.
#[test]
fn a_table_is_written_as_a_table() {
    let body = read(
        "",
        r#"<div class="article-table-scroll"><table class="article-table"><thead><tr><th scope="col">Benchmark</th><th scope="col">Mode</th></tr></thead><tbody><tr><td><a href="https://arxiv.org/abs/2606.29537" target="_blank" rel="noreferrer">OSWorld 2.1</a><br/>(Yuan et al., 2026)</td><td>Computer use</td></tr></tbody></table></div>"#,
    );
    assert!(body.contains("| Benchmark | Mode |\n| --- | --- |\n"), "{body}");
    assert!(body.contains("[OSWorld 2.1](https://arxiv.org/abs/2606.29537)"), "{body}");
}

/// A hostile page: each note cites the next, far past any real page's depth.
#[test]
fn notes_citing_notes_stop_nesting_instead_of_overflowing() {
    let link = |to: usize| format!(r##"<sup><a href="#fn:{to}">{to}</a></sup>"##);
    let notes: String = (1..3000)
        .map(|n| format!(r#"<li id="fn:{n}"><p>note {n} {}</p></li>"#, link(n + 1)))
        .collect();
    let body = read("", &format!(r#"<p>start {}</p><ol class="footnotes">{notes}</ol>"#, link(1)));
    assert!(body.starts_with("start [^1]"), "{}", &body[..200.min(body.len())]);
}

/// Quarto numbers a heading but not the id it makes from it, and "Related
/// work" is often given the id `related`.
#[test]
fn a_numbered_or_related_work_section_is_kept() {
    for (id, heading) in [("navigation", "1.1 Navigation"), ("related", "Related work")] {
        let section = format!(
            r#"<section id="{id}" class="level2"><h2>{heading}</h2><p>You can add a navigation bar to the top of a website.</p></section>{}"#,
            FILLER.repeat(12)
        );
        let body = read("", &section);
        assert!(body.contains(&format!("## {heading}\n\nYou can add")), "{body}");
    }
}

#[test]
fn a_tables_date_stays() {
    let body = read(
        "",
        r#"<table><tr><th>Release</th><th>Date</th></tr><tr><td>Quarto 1.4</td><td><time datetime="2026-01-24">Jan 24, 2026</time></td></tr></table>"#,
    );
    assert!(body.contains("| Quarto 1.4 | Jan 24, 2026 |"), "{body}");
}

/// terrytao.wordpress.com: the sidebar sits beside the post, outside any
/// element named for it, with enough words of its own to stay part of the page.
#[test]
fn a_blogs_sidebar_boxes_are_left_out() {
    let sidebar = r#"<div id="secondary"><div class="widgets"><div id="recent-comments-2" class="widget widget_recent_comments"><h3>Recent Comments</h3><table class="recentcommentsavatar"><tr><td class="recentcommentstexttop">Anonymous on <a href="https://terrytao.wordpress.com/2026/12/20/ai-and-the-infinite-beach-of-mathematics/comment-page-1/#comment-700754">AI and the Infinite Beach of&hellip;</a></td></tr><tr><td class="recentcommentstexttop">Anonymous on <a href="https://terrytao.wordpress.com/2026/12/13/more-posts-repositories/comment-page-1/#comment-700752">More posts, repositories,&hellip;</a></td></tr><tr><td class="recentcommentstexttop">Anonymous on <a href="https://terrytao.wordpress.com/2026/10/10/math-2-0/comment-page-1/#comment-700750">Math 2.0</a></td></tr><tr><td class="recentcommentstexttop">Anonymous on <a href="https://terrytao.wordpress.com/2026/10/10/math-2-0/comment-page-1/#comment-700749">Math 2.0</a></td></tr></table></div><div id="archives-2" class="widget widget_archive"><h3>Archives</h3><ul><li><a href='https://terrytao.wordpress.com/2026/12/'>December 2026</a>&nbsp;(9)</li><li><a href='https://terrytao.wordpress.com/2026/11/'>November 2026</a>&nbsp;(19)</li><li><a href='https://terrytao.wordpress.com/2026/10/'>October 2026</a>&nbsp;(43)</li><li><a href='https://terrytao.wordpress.com/2026/09/'>September 2026</a>&nbsp;(39)</li><li><a href='https://terrytao.wordpress.com/2026/08/'>August 2026</a>&nbsp;(6)</li><li><a href='https://terrytao.wordpress.com/2026/07/'>July 2026</a>&nbsp;(9)</li><li><a href='https://terrytao.wordpress.com/2026/06/'>June 2026</a>&nbsp;(3)</li><li><a href='https://terrytao.wordpress.com/2026/05/'>May 2026</a>&nbsp;(1)</li><li><a href='https://terrytao.wordpress.com/2026/03/'>March 2026</a>&nbsp;(4)</li><li><a href='https://terrytao.wordpress.com/2026/02/'>February 2026</a>&nbsp;(3)</li><li><a href='https://terrytao.wordpress.com/2026/01/'>January 2026</a>&nbsp;(4)</li><li><a href='https://terrytao.wordpress.com/2025/12/'>December 2025</a>&nbsp;(5)</li></ul></div></div></div>"#;
    let html = format!(
        "<html><body><div id=\"primary\">{}</div>{sidebar}</body></html>",
        FILLER.repeat(2)
    );
    let body = convert(&html, "https://example.org/post/", None).expect("an article").body;
    assert!(body.contains("navigational breadcrumbs"), "{body}");
    for junk in ["Recent Comments", "Anonymous on", "Archives", "December 2026"] {
        assert!(!body.contains(junk), "{junk}: {body}");
    }
}

/// SiteOrigin Page Builder puts `widget` on every block of a post.
#[test]
fn a_page_builders_blocks_are_the_article() {
    let block = |n: usize, text: &str| {
        format!(
            r#"<div id="panel-w1-{n}-0-0" class="so-panel widget widget_sow-editor"><div class="so-widget-sow-editor so-widget-sow-editor-base"><div class="siteorigin-widget-tinymce textwidget"><p>Step {n}. {text}</p></div></div></div>"#
        )
    };
    let blocks: String =
        (1..=10).map(|n| block(n, "Breadcrumbs make it easy to see where a page sits.")).collect();
    let picture = r#"<div class="so-panel widget widget_sow-image"><div class="so-widget-sow-image"><img src="https://example.org/wp-content/uploads/breadcrumbs.png" alt="Breadcrumbs"></div></div>"#;
    let html = format!(r#"<html><body><div id="pl-1">{blocks}{picture}</div></body></html>"#);
    let body = convert(&html, "https://example.org/post/", None).expect("an article").body;
    for n in 1..=10 {
        assert!(body.contains(&format!("Step {n}.")), "{body}");
    }
    assert!(body.contains("![Breadcrumbs](https://example.org/wp-content/uploads/breadcrumbs.png)"));
}

/// A hand-written interactive article may call its own figures widgets.
#[test]
fn an_articles_own_widget_figure_is_kept() {
    let figure = r#"<figure class="widget" id="momentum"><canvas width="600" height="300"></canvas><figcaption>Drag the slider to change the momentum.</figcaption></figure>"#;
    let html = format!("<html><body><div>{}{figure}</div></body></html>", FILLER.repeat(12));
    let body = convert(&html, "https://example.org/post/", None).expect("an article").body;
    assert!(body.contains("https://example.org/post/#momentum"), "{body}");
    assert!(body.contains("Drag the slider to change the momentum."), "{body}");
}
