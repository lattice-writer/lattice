//! Which part of the page is the article, and what inside it to leave out.

use super::{ancestors, element_text, is_heading, math, named, regex, squash};
use ego_tree::NodeId;
use regex::Regex;
use scraper::{ElementRef, Html};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use url::Url;

pub(super) struct Article<'a> {
    /// The elements to read, in order: a title block, the body, appendices.
    pub(super) roots: Vec<ElementRef<'a>>,
    pub(super) dropped: HashSet<NodeId>,
}

/// Class and id words that mark page furniture.
static FURNITURE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)(?:^|[_-])(toc|breadcrumbs?|shar(?:e|ing)|social|respond|newsletter",
        r"|subscri(?:be|ption)|related(?:-posts)?|sidebar|pagination|pager|cookie|navbar",
        r"|navigation|entrynavigation|byline|author-list|author-note",
        r"|(?:post|entry|article|blog|essay|page)-?meta|publish-metadata|date-wrap|submitted",
        r"|topic-cards|eyebrow|table-of-contents|article-outline|sr-only|visually-hidden",
        r"|screen-reader-text|headerlink|copy-?(?:button|btn|code)|edit-link|donate|reward",
        r"|pay|d-hover-box|crumbs|post-end|postfoot|upvotes?|margin-toggle|sidenote-number",
        r"|press-(?:inquiries|contacts?)|media-contacts?)",
        r"(?:$|[_-])"
    ))
    .unwrap()
});

/// Class words of a box that may only list what the page is filed under.
static FILED_UNDER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|[_-])(?:topics?|tags?)(?:$|[_-])").unwrap());

/// Headings of what an article ends with, which a page may set after its body.
static CLOSING_MATTER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^(?:acknowledge?ments?|appendix|appendices|footnotes|endnotes",
        r"|references|bibliography|致谢|鸣谢|附录|参考文献)(?:$|[\s:：(])",
    ))
    .unwrap()
});

static COMMENT_SECTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^(?:comments|comment-?(?:list|section|area|respond)|commentlist",
        r"|commentslistsection-root|disqus\w*|giscus|utterances)$",
    ))
    .unwrap()
});

/// Elements that are never part of an article's text.
const NEVER: &[&str] = &[
    "script",
    "style",
    "template",
    "nav",
    "button",
    "form",
    "input",
    "select",
    "textarea",
    "dialog",
    "object",
    "d-contents",
    "d-front-matter",
    "d-byline",
    "d-bibliography",
    "d-citation-list",
    "d-footnote-list",
    "d-hover-box",
    "distill-header",
    "distill-footer",
    "footer",
    "link",
    "meta",
];

/// The language asked for by the address, else the page's own.
fn language(document: &Html, url: &Url) -> String {
    url.query_pairs()
        .find(|pair| matches!(pair.0.as_ref(), "lang" | "hl" | "locale"))
        .map(|pair| pair.1.to_string())
        .or_else(|| document.root_element().attr("lang").map(str::to_string))
        .unwrap_or_default()
        .to_lowercase()
}

/// The same article written in several languages side by side: all but the
/// asked-for one are dropped, and that one is kept though the page hides it.
fn pick_language(body: ElementRef, want: &str, dropped: &mut HashSet<NodeId>) -> HashSet<NodeId> {
    let mut kept = HashSet::new();
    for parent in body.descendent_elements() {
        let mut by_tag: HashMap<&str, Vec<(String, ElementRef)>> = HashMap::new();
        for child in parent.child_elements() {
            // On a code sample `data-lang` names the programming language.
            let code_language = || {
                child
                    .attr("data-lang")
                    .filter(|_| !child.descendent_elements().any(|x| x.value().name() == "pre"))
            };
            if let Some(lang) = child.attr("lang").or(child.attr("data-l")).or_else(code_language) {
                by_tag.entry(child.value().name()).or_default().push((lang.to_lowercase(), child));
            }
        }
        for versions in by_tag.values() {
            let distinct: HashSet<&str> = versions.iter().map(|v| v.0.as_str()).collect();
            if distinct.len() < 2 || versions.len() > 8 || !versions.iter().all(|v| v.0.len() <= 7)
            {
                continue;
            }
            let pick = versions
                .iter()
                .find(|v| v.0 == want)
                .or_else(|| {
                    versions
                        .iter()
                        .find(|v| want.get(..2).is_some_and(|short| v.0.starts_with(short)))
                })
                .or_else(|| versions.iter().find(|v| v.1.attr("hidden").is_none()))
                .map(|v| v.0.clone())
                .unwrap_or_default();
            for (lang, element) in versions {
                if *lang == pick {
                    kept.insert(element.id());
                } else {
                    dropped.insert(element.id());
                }
            }
        }
    }
    kept
}

pub(super) fn choose<'a>(document: &'a Html, url: &Url) -> Article<'a> {
    let root = document.root_element();
    let body = root.child_elements().find(|e| e.value().name() == "body").unwrap_or(root);
    let mut dropped = HashSet::new();
    let kept = pick_language(body, &language(document, url), &mut dropped);

    let bare = |text: &str| {
        text.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    let titles: String = root
        .descendent_elements()
        .filter(|e| {
            e.value().name() == "title"
                || (e.value().name() == "meta" && e.attr("property") == Some("og:title"))
        })
        .map(|e| bare(&(element_text(e) + e.attr("content").unwrap_or(""))) + "|")
        .collect();
    // The page's own title heading: it goes to the front matter, not the body.
    let title_heading = body
        .descendent_elements()
        .find(|e| e.value().name() == "h1" && titles.contains(&bare(&element_text(*e))))
        .map(|e| e.id());
    let whole = weight(body, &dropped).max(1);

    for element in body.descendent_elements() {
        let name = element.value().name();
        if dropped.contains(&element.id()) || element.ancestors().any(|a| dropped.contains(&a.id()))
        {
            continue;
        }
        let inside_math = || ancestors(&element).any(|a| math::is_math(&a));
        if math::is_math(&element)
            || inside_math()
            || matches!(name, "html" | "body" | "main" | "article" | "d-article")
                && !kept.contains(&element.id())
                && element.attr("hidden").is_none()
        {
            continue;
        }
        let style = element.attr("style").unwrap_or("").replace(' ', "");
        // An id is often a section's own title ("related-work"), so it must
        // match whole.
        let labelled = |pattern: &Regex| {
            element.attr("id").is_some_and(|id| {
                pattern.find(id).is_some_and(|found| found.as_str() == id)
                    && !is_titled_section(&element, id)
            }) || element
                .value()
                .classes()
                .any(|class| !class.contains([':', '[', '(']) && pattern.is_match(class))
        };
        let hidden = name == "noscript" && !is_script_figure(&element)
            || (element.attr("hidden").is_some() || style.contains("display:none"))
                && !kept.contains(&element.id())
            || element.attr("aria-hidden") == Some("true")
                && !element
                    .descendent_elements()
                    .any(|x| math::is_math(&x) || x.value().name() == "img");
        // A gist's comments sit under its file in GitHub's discussion box,
        // which on other GitHub pages also holds the post itself.
        let gist_discussion = || {
            element.value().classes().any(|c| c == "js-discussion")
                && ancestors(&element).any(|a| a.value().classes().any(|c| c == "gist-content"))
        };
        let comments = || {
            gist_discussion()
                || labelled(&COMMENT_SECTION)
                    && !element.descendent_elements().any(|x| named(&x, &["h1", "article"]))
        };
        // WordPress marks a sidebar box "widget", and so do some page builders
        // the blocks of a post: only one outside the article is furniture.
        let sidebar_box = || {
            let classed =
                |e: &ElementRef, names: &[&str]| e.value().classes().any(|c| names.contains(&c));
            classed(&element, &["widget", "widgets", "widget-area"])
                && name != "figure"
                && !std::iter::once(element).chain(ancestors(&element)).any(|e| {
                    e.value().name() == "article"
                        || classed(&e, &["so-panel", "entry-content", "post-content"])
                })
                && !element.descendent_elements().any(|x| named(&x, &["h1", "article", "canvas"]))
        };
        let furniture = || {
            (labelled(&FURNITURE) || sidebar_box())
                && (weight(element, &dropped) * 8 < whole && !is_section_heading(&element))
                // A heading's own link wraps its words.
                && !(name == "a"
                    && !element_text(element).trim().is_empty()
                    && element
                        .parent()
                        .and_then(ElementRef::wrap)
                        .is_some_and(|parent| is_heading(&parent)))
        };
        // Around the title, only a sentence of its own (a summary) is kept.
        let beside_title = || {
            ancestors(&element).any(|a| {
                named(&a, &["d-title", "header"])
                    && a.descendent_elements().any(|x| x.value().name() == "h1")
            }) && !matches!(name, "h1" | "h2")
                && !element.descendent_elements().any(|x| is_lead(&x))
                && !ancestors(&element).any(|a| is_lead(&a))
        };
        let repeated_title = || name == "h1" && Some(element.id()) == title_heading;
        // Notion draws a page's comment threads beside and before its text.
        let notion_comment =
            || element.value().classes().any(|c| c == "notion-margin-discussion-item");
        if NEVER.contains(&name)
            || notion_comment()
            || name == "time" && !is_in_sentence(&element)
            || hidden
            || beside_title()
            || comments()
            || furniture()
            || is_filed_under(element)
            || repeated_title()
            || is_contents_list(element)
        {
            // A code block's own buttons go; the block itself never does, unless
            // a reader wrote it in a comment.
            let holds_code = name != "button"
                && !comments()
                && !named(&element, &["nav", "script", "template", "footer", "noscript"])
                && element.descendent_elements().any(|x| x.value().name() == "pre");
            if !holds_code {
                dropped.insert(element.id());
            }
        }
    }

    // The smallest element still holding almost all of the running text.
    let all = weight(body, &dropped).max(1);
    let mut main = body;
    while let Some(child) = main
        .child_elements()
        .find(|c| !dropped.contains(&c.id()) && weight(*c, &dropped) * 100 >= all * 85)
    {
        if named(&child, &["p", "ul", "ol", "table", "pre", "blockquote"]) || math::is_math(&child)
        {
            break;
        }
        main = child;
    }
    let inside_main =
        |id: NodeId| main.id() == id || main.descendent_elements().any(|x| x.id() == id);
    let mut roots = Vec::new();
    let title_block = title_heading.and_then(|id| document.tree.get(id)).and_then(|heading| {
        heading.ancestors().filter_map(ElementRef::wrap).find(|a| named(a, &["d-title", "header"]))
    });
    if !inside_main(title_heading.unwrap_or_else(|| main.id())) {
        let heading = title_heading.and_then(|id| document.tree.get(id)).and_then(ElementRef::wrap);
        roots.extend(heading.and_then(|heading| picture_above(heading, main, &dropped)));
    }
    if let Some(block) = title_block.filter(|block| !inside_main(block.id())) {
        roots.push(block);
    }
    roots.push(main);
    roots.extend(closing_sections(main, &dropped));
    for appendix in body.descendent_elements().filter(|x| x.value().name() == "d-appendix") {
        if !inside_main(appendix.id()) {
            roots.push(appendix);
        }
    }
    Article { roots, dropped }
}

/// A box of topic or tag links: nothing in it but links and what labels them.
fn is_filed_under(element: ElementRef) -> bool {
    if !named(&element, &["div", "section", "aside", "ul", "p"])
        || !element.value().classes().any(|class| FILED_UNDER.is_match(class))
    {
        return false;
    }
    let letters = |text: &str| text.chars().filter(|c| c.is_alphanumeric()).count();
    let linked: usize = element
        .descendent_elements()
        .filter(|x| x.value().name() == "a" || is_heading(x))
        .filter(|x| !ancestors(x).any(|a| a.value().name() == "a" || is_heading(&a)))
        .map(|x| letters(&element_text(x)))
        .sum();
    // Room for a label such as "Filed under:".
    element.descendent_elements().any(|x| x.value().name() == "a")
        && letters(&element_text(element)) <= linked + 12
}

/// The picture a page sets above its title, outside the part read as the
/// article. A logo or an author's portrait is not it, and neither are several
/// pictures together.
fn picture_above<'a>(
    title: ElementRef<'a>, main: ElementRef<'a>, dropped: &HashSet<NodeId>,
) -> Option<ElementRef<'a>> {
    let source = |image: &ElementRef| {
        image.attr("data-src").or_else(|| image.attr("src")).unwrap_or("").to_string()
    };
    let small = |image: &ElementRef, side: &str, least: u32| {
        let styled = || {
            let style = image.attr("style")?.replace(' ', "");
            let value =
                style.split(';').find_map(|rule| rule.strip_prefix(side)?.strip_prefix(':'));
            value?.strip_suffix("px").map(str::to_string)
        };
        let written = image.attr(side).map(str::to_string).or_else(styled);
        written.and_then(|s| s.parse::<u32>().ok()).is_some_and(|size| size < least)
    };
    for block in ancestors(&title).take(4) {
        if block.id() == main.id() || main.ancestors().any(|a| a.id() == block.id()) {
            return None;
        }
        let pictures: Vec<ElementRef> = block
            .descendent_elements()
            .take_while(|x| x.id() != title.id())
            .filter(|x| x.value().name() == "img")
            .filter(|image| {
                let around = || std::iter::once(*image).chain(ancestors(image).take(3));
                !around().any(|e| {
                    dropped.contains(&e.id())
                        || named(&e, &["a", "nav"])
                        || e.value().classes().chain(e.attr("alt")).any(|word| {
                            regex!(r"(?i)avatar|logo|icon|author|profile|headshot").is_match(word)
                        })
                }) && !small(image, "width", 300)
                    && !small(image, "height", 120)
                    && !source(image).is_empty()
                    && !source(image).starts_with("data:")
                    && !source(image).split('?').next().unwrap_or("").ends_with(".svg")
            })
            .collect();
        if pictures.is_empty() {
            continue;
        }
        let [picture] = pictures[..] else { return None };
        let repeated = main
            .descendent_elements()
            .any(|x| x.value().name() == "img" && source(&x) == source(&picture));
        // The walk reads an element's children, so the picture's holder.
        let holder = ancestors(&picture).find(|a| a.value().name() != "picture")?;
        return (!repeated).then_some(holder);
    }
    None
}

/// Acknowledgments and the like that the page lays out after its body, still
/// inside the article.
fn closing_sections<'a>(main: ElementRef<'a>, dropped: &HashSet<NodeId>) -> Vec<ElementRef<'a>> {
    let article = |e: &ElementRef| named(e, &["article", "main"]);
    if article(&main) || !ancestors(&main).any(|a| article(&a)) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for element in std::iter::once(main).chain(ancestors(&main)) {
        if article(&element) {
            break;
        }
        for sibling in element.next_siblings().filter_map(ElementRef::wrap) {
            let closing = sibling
                .descendent_elements()
                .find(|x| is_section_heading(x))
                .is_some_and(|h| CLOSING_MATTER.is_match(&squash(&element_text(h))));
            // `d-appendix` elements are read on their own.
            if closing && !dropped.contains(&sibling.id()) && sibling.value().name() != "d-appendix"
            {
                out.push(sibling);
            }
        }
    }
    out
}

/// A list of links into the page itself.
fn is_contents_list(element: ElementRef) -> bool {
    if !named(&element, &["ul", "ol", "div", "aside", "details", "section"]) {
        return false;
    }
    let links: Vec<ElementRef> =
        element.descendent_elements().filter(|x| x.value().name() == "a").collect();
    let into_page = |link: &ElementRef| {
        link.attr("href").is_some_and(|h| h.contains('#') && h.len() > 1 && !h.contains("fn"))
    };
    if links.len() < 3 || !links.iter().all(into_page) {
        return false;
    }
    let text = squash(&element_text(element)).len();
    let linked: usize = links.iter().map(|link| squash(&element_text(*link)).len()).sum();
    linked * 10 >= text * 8
}

/// A figure drawn by script leaves only a line asking for JavaScript.
pub(super) fn is_script_figure(element: &ElementRef) -> bool {
    if element.value().name() != "noscript" {
        return false;
    }
    let text = element_text(*element);
    text.to_lowercase().contains("javascript")
        && !text.contains('<')
        && text.len() < 300
        && element.parent().and_then(ElementRef::wrap).is_some_and(|parent| {
            parent.value().name() != "body"
                && squash(&element_text(parent)).len() <= squash(&text).len() + 2
        })
}

/// A paragraph long enough, or finished enough, to be a summary of its own.
pub(super) fn is_lead(element: &ElementRef) -> bool {
    if element.value().name() != "p" {
        return false;
    }
    let text = squash(&element_text(*element));
    let length = text.chars().count();
    length >= 40 && (text.ends_with(['.', '!', '?', '。', ':']) || length > 120)
}

/// A section named after its own heading, as Pandoc, Quarto and Sphinx write
/// them: a section about navigation is not the page's navigation.
fn is_titled_section(element: &ElementRef, id: &str) -> bool {
    let bare = |text: &str| {
        text.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    let section = element.value().name() == "section"
        || element.value().classes().any(|c| c == "section" || c.starts_with("level"));
    let titled = |heading: ElementRef| {
        let text = element_text(heading);
        // Quarto and Pandoc can number a heading and not the id made from it.
        let number = regex!(r"^\s*(?:\d+(?:\.\d+)*|[A-Z](?:\.\d+)+)\.?\s+");
        let (whole, unnumbered) = (bare(&text), bare(&number.replace(&text, "")));
        let id = bare(id);
        whole == id || unnumbered == id || id == "related" && unnumbered == "relatedwork"
    };
    section
        && element.child_elements().next().is_some_and(|first| is_heading(&first) && titled(first))
}

/// A date written into running text, unlike a byline's.
fn is_in_sentence(time: &ElementRef) -> bool {
    // A table's cell may hold nothing but its date.
    ancestors(time).any(|a| named(&a, &["td", "th"]))
        || ancestors(time)
            .find(|a| named(a, &["p", "li", "dd", "blockquote", "figcaption"]))
            .is_some_and(|block| {
                let around = squash(&element_text(block)).chars().count();
                around.saturating_sub(squash(&element_text(*time)).chars().count()) >= 40
            })
}

fn is_section_heading(element: &ElementRef) -> bool {
    named(element, &["h2", "h3", "h4", "h5", "h6"])
}

/// How much running text an element holds, links and dropped parts left out.
fn weight(element: ElementRef, dropped: &HashSet<NodeId>) -> usize {
    let mut total = 0;
    let mut pending = vec![*element];
    while let Some(node) = pending.pop() {
        if dropped.contains(&node.id()) {
            continue;
        }
        if let Some(text) = node.value().as_text() {
            total += text.split_whitespace().map(|w| w.chars().count() + 1).sum::<usize>();
            continue;
        }
        if let Some(element) = ElementRef::wrap(node) {
            if named(&element, &["a", "script", "style", "svg", "noscript", "template"]) {
                continue;
            }
        }
        pending.extend(node.children());
    }
    total
}
