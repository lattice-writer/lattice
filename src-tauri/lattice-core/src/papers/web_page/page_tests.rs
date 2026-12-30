//! Markup from real pages whose article the converter once lost, garbled or
//! buried. The rule is the task of checking many more web pages: the writer
//! gets the article, all of it, and not the page around it.

use super::convert;

// Enough of an article that the fragment beside it is not the whole of it.
const PROSE: &str = "<p>For months now, I've started to notice that many industry practices for architecture and modeling research have not really percolated into academia.</p><p>There has been a host of very informative tech report releases this fall, and many of the pretraining recipes, notably scaling methodology, were aspects I had picked up during my summer internship.</p><p>Compute efficiency, one metric crucial to scaling progress in industry, has really molded how I think about pretraining and architecture research recently, and I would like to see it more prevalent in academic papers.</p><p>Hopefully by the end of this blog, you will be able to understand how even small-scale research, done right, can predictably lead to large-scale improvements.</p>";

fn read(body: &str) -> String {
    let html = format!("<html><body><article>{body}</article></body></html>");
    convert(&html, "https://example.org/post/", None).expect("an article").body
}

/// lesswrong.com and alignmentforum.org stream the post after the page, and
/// their own script moves it into place.
#[test]
fn a_post_streamed_behind_a_placeholder_is_read_where_it_belongs() {
    let body = read(concat!(
        r#"<h1>Title</h1><!--$?--><template id="B:4"></template><div class="DelayedLoading-spinner">Loading</div><!--/$-->"#,
        r#"<p>After the post.</p><div hidden id="S:4"><p>There has been a lot of discussion about which values an AI should have.</p></div>"#,
        r#"<script>$RC("B:4","S:4")</script>"#,
    ));
    let post = body.find("There has been a lot of discussion").expect(&body);
    assert!(post < body.find("After the post.").unwrap(), "{body}");
    assert!(!body.contains("Loading"), "{body}");
}

/// vllm.ai/blog: a copy button sits beside each listing inside a figure.
#[test]
fn a_listing_with_a_copy_button_is_not_an_interactive_figure() {
    let body = read(&[
        PROSE,
        r#"<figure data-rehype-pretty-code-figure=""><div class="relative group my-4"><button aria-label="Copy code"><svg viewBox="0 0 24 24"><rect width="14" height="14" x="8" y="8"></rect></svg></button><pre data-language="bash"><code data-language="bash"><span data-line=""><span>$</span><span> pip</span><span> install</span><span> vllm</span></span></code></pre></div></figure>"#,
    ].concat());
    assert!(body.ends_with("\n\n```bash\n$ pip install vllm\n```\n"), "{body}");
}

/// neocognition.io/blog/apprentice-bench: a demo's buttons redraw its table.
#[test]
fn a_demo_with_buttons_and_a_table_is_linked_not_transcribed() {
    let body = read(&[PROSE, concat!(
        r#"<figure class="article-fig" data-source-key="top-10"><div class="bx"><button>1. The bill arrives</button><button>2. Draft bill</button>"#,
        r#"<table><tr><td>Vendor</td><td>not set</td></tr></table></div><figcaption>The AP clerk gets an email with an attached invoice PDF.</figcaption></figure>"#,
    )].concat());
    assert!(body.contains("[Interactive figure on the web page]"), "{body}");
    assert!(!body.contains("not set"), "{body}");
}

/// doc.rust-lang.org/book hides the lines that only make the sample compile.
#[test]
fn a_listings_hidden_lines_stay_hidden() {
    let body = read(concat!(
        "<pre class=\"playground\"><code class=\"language-rust edition2024\"><span class=\"boring\">#![allow(unused)]\n</span>",
        "<span class=\"boring\">fn main() {\n</span>let s = \"hello\";\n<span class=\"boring\">}</span></code></pre>",
    ));
    assert_eq!(body, "```rust\nlet s = \"hello\";\n```\n");
}

/// juejin.cn puts a bar of its own inside each listing.
#[test]
fn a_listings_header_bar_is_not_code() {
    let body = read(concat!(
        r#"<pre><div class="code-block-extension-header"><div class="code-block-extension-headerRight"><span class="txt">代码解读</span><div class="code-block-extension-copyCodeBtn">复制代码</div></div></div>"#,
        r#"<code class="hljs javascript">alert(document.cookie)</code></pre>"#,
    ));
    assert!(body.contains("alert(document.cookie)"), "{body}");
    assert!(!body.contains("代码解读") && !body.contains("复制代码"), "{body}");
}

/// huggingface.co/blog/modernbert tags each sample with its language in
/// `data-lang`, which elsewhere marks translations of one text.
#[test]
fn samples_in_several_programming_languages_are_all_kept() {
    let body = read(concat!(
        "<div class=\"vm-code\" data-lang=\"bash\"><pre><code class=\"language-bash\">pip install flash-attn\n</code></pre><button class=\"vm-copy\">Copy</button></div>",
        "<p>Using <code>AutoModelForMaskedLM</code>:</p>",
        "<div class=\"vm-code\" data-lang=\"python\"><pre><code class=\"language-python\">from transformers import AutoTokenizer\n</code></pre><button class=\"vm-copy\">Copy</button></div>",
    ));
    assert!(body.contains("pip install flash-attn"), "{body}");
    assert!(body.contains("from transformers import AutoTokenizer"), "{body}");
}

/// en.wikipedia.org keeps a formula's TeX in the template data.
#[test]
fn a_wikipedia_formula_keeps_its_operator_names() {
    let body = read(
        r#"<p>For example, <math class="mwe-math-element mwe-math-element-inline" typeof="mw:Extension/math" data-mw='{"name":"math","attrs":{},"body":{"extsrc":"\\operatorname{arg\\,max}(1, 5, 10) = (0, 0, 1),"}}'><mrow><mstyle><mi>a</mi><mi>r</mi><mi>g</mi></mstyle></mrow></math></p>"#,
    );
    assert_eq!(body, "For example, $\\operatorname{arg\\,max}(1, 5, 10) = (0, 0, 1),$\n");
}

/// Notion draws the comment threads before the page's text.
#[test]
fn notion_margin_comments_are_not_the_article() {
    let body = read(concat!(
        r#"<div class="notion-margin-discussion-item"><div class="notion-selectable notion-text-block">this part is a reader's margin note, not the post</div></div>"#,
        r#"<div class="notion-page-content"><p>GPT-3.5 did not appear out of nowhere.</p></div>"#,
    ));
    assert_eq!(body, "GPT-3.5 did not appear out of nowhere.\n");
}

/// ruanyifeng.com and lesswrong.com: readers' comments, some holding code.
#[test]
fn comments_holding_code_are_left_out() {
    for section in [r#"id="comments" class="comments""#, r#"class="CommentsListSection-root""#] {
        let body = read(&format!(
            "<p>So much for React hooks.</p><div {section}><div class=\"comment-content\"><blockquote><pre>引用Jimmy的发言：</pre></blockquote><p>那个是我有意为之。</p></div></div>",
        ));
        assert_eq!(body, "So much for React hooks.\n", "{section}");
    }
}

/// gist.github.com: the comments under the file.
#[test]
fn a_gists_comments_are_left_out() {
    let body = read(concat!(
        r#"<div class="gist-content"><div class="file"><p>A pattern for building personal knowledge bases.</p></div>"#,
        r#"<div class="js-discussion"><div class="comment-body js-comment-body"><p>Nice to see this implemented!</p></div></div></div>"#,
    ));
    assert_eq!(body, "A pattern for building personal knowledge bases.\n");
}

/// science.nasa.gov ends each release with cards for its other topics.
#[test]
fn cards_for_other_topics_are_left_out() {
    let body = read(&[PROSE, concat!(
        "<p>This side-by-side comparison shows a Hubble image of the massive star cluster NGC 346 versus a Webb image of the same cluster.</p>",
        r#"<div class="hds-topic-cards nasa-gb-align-full"><div class="label">Keep Exploring</div><h2>Related Topics</h2></div>"#,
    )].concat());
    assert!(!body.contains("Related Topics") && !body.contains("Keep Exploring"), "{body}");
}

/// aws.amazon.com/blogs: each item's heading starts with its picture.
#[test]
fn a_linked_picture_inside_a_heading_is_kept() {
    let body = read(&[PROSE, concat!(
        r#"<h3><a href="https://example.org/SageMaker-feat-img-2024.png"><img src="https://example.org/SageMaker-feat-img-2024-300x150.png" alt="SageMaker" width="300" height="150"></a>"#,
        r#"<a href="/blogs/aws/lakehouse/">Simplify analytics with SageMaker Lakehouse</a>.</h3>"#,
    )].concat());
    assert!(body.contains("\n### [Simplify analytics with SageMaker Lakehouse]"), "{body}");
    assert!(
        body.contains("![SageMaker](https://example.org/SageMaker-feat-img-2024-300x150.png)"),
        "{body}"
    );
}

/// react.dev stacks a label over the title of a collapsed note.
#[test]
fn a_summarys_label_and_title_stay_apart() {
    let body = read(&[PROSE, "<details><summary><h5>Deep Dive</h5><div><h4>How does React know which state to return?</h4></div></summary><p>Hooks rely on a stable call order.</p></details>"].concat());
    assert!(
        body.contains("<summary>Deep Dive How does React know which state to return?</summary>"),
        "{body}"
    );
}
