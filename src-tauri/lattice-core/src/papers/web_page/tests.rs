//! Each way a real page writes a formula, on markup taken from that page, and
//! what the page's own words must never turn into. The rules are the task of
//! reading blog pages: take the author's TeX, and write only Markdown that says
//! what the page says.

use super::convert;

fn read(head: &str, body: &str) -> String {
    let html = format!("<html><head>{head}</head><body><article>{body}</article></body></html>");
    convert(&html, "https://example.org/post/", None).expect("an article").body
}

/// transformer-circuits and distill.pub.
#[test]
fn a_d_math_element_holds_its_tex() {
    let body = read("", "<p>low-rank matrices <d-math>W_Q^TW_K</d-math> and</p>");
    assert_eq!(body, "low-rank matrices $W_Q^TW_K$ and\n");
}

/// thinkingmachines.ai/blog/lora: KaTeX's MathML carries the source.
#[test]
fn katex_mathml_gives_the_annotated_source_once() {
    let body = read(
        "",
        r#"<p>so <span class="katex"><span class="katex-mathml"><math xmlns="http://www.w3.org/1998/Math/MathML"><semantics><mrow><msup><mi>W</mi><mo mathvariant="normal" lspace="0em" rspace="0em">′</mo></msup><mo>=</mo><mi>W</mi><mo>+</mo><mi>γ</mi><mi>B</mi><mi>A</mi></mrow><annotation encoding="application/x-tex">W&#39; = W + \gamma BA</annotation></semantics></math></span></span></p>"#,
    );
    assert_eq!(body, "so $W' = W + \\gamma BA$\n");
}

/// worldlabs.ai/blog/atlas-paper: MathJax drew SVG and kept no source.
#[test]
fn a_mathjax_drawing_is_read_from_its_node_names() {
    let body = read(
        "",
        r##"<p>copy <span role="img" aria-label="b"><mjx-container class="MathJax" jax="SVG"><svg style="vertical-align:-0.014ex" xmlns="http://www.w3.org/2000/svg" width="1.446ex" height="1.584ex" focusable="false" viewBox="0 -694 639 700" xmlns:xlink="http://www.w3.org/1999/xlink" aria-hidden="true"><g stroke="currentColor" fill="currentColor" stroke-width="0" transform="scale(1,-1)"><g data-mml-node="math"><g data-mml-node="TeXAtom" data-mjx-texclass="ORD"><g data-mml-node="mi"><use data-c="1D41B" xlink:href="#MJX-1-TEX-B-1D41B"></use></g></g></g></g></svg></mjx-container></span></p>"##,
    );
    assert_eq!(body, "copy $\\mathbf{b}$\n");
}

/// hazyresearch.stanford.edu: KaTeX drew HTML only.
#[test]
fn a_katex_layout_without_source_is_reconstructed() {
    let body = read(
        "",
        // KaTeX sets zero width spaces in its layout; spelled out so the source shows them.
        &r#"<p>Let <span class="katex"><span class="katex-html" aria-hidden="true"><span class="base"><span class="strut" style="height:0.625em;vertical-align:-0.19444em;"></span><span class="mord"><span class="mord mathnormal">μ</span><span class="msupsub"><span class="vlist-t vlist-t2"><span class="vlist-r"><span class="vlist" style="height:0.32833099999999993em;"><span style="top:-2.5500000000000003em;margin-left:0em;margin-right:0.05em;"><span class="pstrut" style="height:2.7em;"></span><span class="sizing reset-size6 size3 mtight"><span class="mord mathnormal mtight">A</span></span></span></span><span class="vlist-s">ZWSP</span></span><span class="vlist-r"><span class="vlist" style="height:0.15em;"><span></span></span></span></span></span></span><span class="mpunct">,</span><span class="mspace" style="margin-right:0.16666666666666666em;"></span><span class="mord"><span class="mord mathnormal">μ</span><span class="msupsub"><span class="vlist-t vlist-t2"><span class="vlist-r"><span class="vlist" style="height:0.32833099999999993em;"><span style="top:-2.5500000000000003em;margin-left:0em;margin-right:0.05em;"><span class="pstrut" style="height:2.7em;"></span><span class="sizing reset-size6 size3 mtight"><span class="mord mathnormal mtight" style="margin-right:0.05017em;">B</span></span></span></span><span class="vlist-s">ZWSP</span></span><span class="vlist-r"><span class="vlist" style="height:0.15em;"><span></span></span></span></span></span></span></span></span></span> be the mean keys</p>"#.replace("ZWSP", "\u{200b}"),
    );
    assert_eq!(body, "Let $\\mu_A,\\mu_B$ be the mean keys\n");
}

/// terrytao.wordpress.com: formulas are pictures with the source as their text.
#[test]
fn a_formula_picture_gives_its_alt_text() {
    let body = read(
        "",
        r#"<p>Let <img src="https://s0.wp.com/latex.php?latex=%7BA+%5Csubset+%7B%5Cbf+F%7D_2%5En%7D&#038;bg=ffffff&#038;fg=000000&#038;s=0&#038;c=20201002" srcset="https://s0.wp.com/latex.php?latex=%7BA+%5Csubset+%7B%5Cbf+F%7D_2%5En%7D&#038;bg=ffffff&#038;fg=000000&#038;s=0&#038;c=20201002 1x, https://s0.wp.com/latex.php?latex=%7BA+%5Csubset+%7B%5Cbf+F%7D_2%5En%7D&#038;bg=ffffff&#038;fg=000000&#038;s=0&#038;c=20201002&#038;zoom=4.5 4x" alt="{A &#92;subset {&#92;bf F}_2^n}" class="latex" /> be</p>"#,
    );
    assert_eq!(body, "Let ${A \\subset {\\bf F}_2^n}$ be\n");
}

/// lilianweng.github.io: TeX typed into the text, read by the page's script.
#[test]
fn typed_delimiters_follow_the_page_configuration() {
    let body = read(
        r#"<script>
  MathJax = {
    tex: {
      inlineMath: [['$', '$'], ['\\(', '\\)']],
      displayMath: [['$$','$$'], ['\\[', '\\]']],
      processEscapes: true,
      processEnvironments: true
    },
    options: {
      skipHtmlTags: ['script', 'noscript', 'style', 'textarea', 'pre']
    }
  };

  window.addEventListener('load', (event) => {
      document.querySelectorAll("mjx-container").forEach(function(x){
        x.parentElement.classList += 'has-jax'})
    });

</script>"#,
        r#"<p>Given a data point sampled from a real data distribution $\mathbf{x}_0 \sim q(\mathbf{x})$, let us define a <em>forward diffusion process</em> in which we add small amount of Gaussian noise to the sample in $T$ steps, producing a sequence of noisy samples $\mathbf{x}_1, \dots, \mathbf{x}_T$. The step sizes are controlled by a variance schedule $\{\beta_t \in (0, 1)\}_{t=1}^T$.</p>
<div>
$$
q(\mathbf{x}_t \vert \mathbf{x}_{t-1}) = \mathcal{N}(\mathbf{x}_t; \sqrt{1 - \beta_t} \mathbf{x}_{t-1}, \beta_t\mathbf{I}) \quad
q(\mathbf{x}_{1:T} \vert \mathbf{x}_0) = \prod^T_{t=1} q(\mathbf{x}_t \vert \mathbf{x}_{t-1})
$$
</div>
<p>The data sample $\mathbf{x}_0$ gradually loses its distinguishable features as the step $t$ becomes larger. Eventually when $T \to \infty$, $\mathbf{x}_T$ is equivalent to an isotropic Gaussian distribution.</p>"#,
    );
    assert!(body.contains("variance schedule $\\{\\beta_t \\in (0, 1)\\}_{t=1}^T$."), "{body}");
    assert!(body.contains("\n\n$$\nq(\\mathbf{x}_t \\vert \\mathbf{x}_{t-1}) = "), "{body}");
    assert!(body.contains("\n$$\n\nThe data sample"), "{body}");
}

#[test]
fn page_words_never_become_markup() {
    let body = read("", r"<p>Type \[x\] and &lt;img src=x onerror=a()&gt; for 5 * 3</p>");
    assert_eq!(body, "Type &#92;[x&#92;] and \\<img src=x onerror=a()> for 5 \\* 3\n");
}

#[test]
fn a_dollar_inside_a_formula_cannot_end_it() {
    let body = read("", r"<p><d-math>\text{if $x&lt;y$}</d-math></p>");
    assert_eq!(body, "$\\text{if \\(x<y\\)}$\n");
}

#[test]
fn a_link_that_would_run_a_script_is_only_its_words() {
    let body = read("", "<p><a href='javascript:alert(1)'>press</a> <a href='/a(b)'>here</a></p>");
    assert_eq!(body, "press [here](https://example.org/a%28b%29)\n");
}
