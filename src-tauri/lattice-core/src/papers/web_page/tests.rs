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

/// kexue.fm: MathJax 2 keeps the TeX in a script beside its drawing.
#[test]
fn a_mathjax_2_script_is_read_once_and_its_drawing_dropped() {
    let body = read(
        "",
        r##"<p>取<span class="MathJax_Preview" style="color: inherit;"></span><span class="MathJax notranslate" id="MathJax-Element-3-Frame" tabindex="0" data-mathml="&lt;math xmlns=&quot;http://www.w3.org/1998/Math/MathML&quot;&gt;&lt;mtext&gt;msign&lt;/mtext&gt;&lt;/math&gt;" role="presentation" style="position: relative;"><nobr aria-hidden="true"><span class="math" id="MathJax-Span-81" style="width: 2.899em; display: inline-block;"><span style="display: inline-block; position: relative; width: 2.574em; height: 0px; font-size: 111%;"><span style="position: absolute; clip: rect(1.326em, 1002.56em, 2.587em, -1000em); top: -2.188em; left: 0em;"><span class="mrow" id="MathJax-Span-82"><span class="mtext" id="MathJax-Span-83" style="font-family: MathJax_Main;">msign</span></span><span style="display: inline-block; width: 0px; height: 2.188em;"></span></span></span><span style="display: inline-block; overflow: hidden; vertical-align: -0.3em; border-left: 0px solid; width: 0px; height: 1.114em;"></span></span></nobr><span class="MJX_Assistive_MathML" role="presentation"><math xmlns="http://www.w3.org/1998/Math/MathML"><mtext>msign</mtext></math></span></span><script type="math/tex" id="MathJax-Element-3">\text{msign}</script>是</p>"##,
    );
    assert_eq!(body, "取$\\text{msign}$是\n");
}

/// MathJax 4's own drawing names the TeX on its root.
#[test]
fn a_mathjax_4_drawing_gives_its_data_latex() {
    let body = read(
        "",
        r#"<p>The attention weight <mjx-container class="MathJax" jax="CHTML"><mjx-math data-latex="\alpha_{ij} = \frac{e^{s_{ij}}}{\sum_k e^{s_{ik}}}" class="NCM-N"><mjx-msub data-latex="\alpha_{i j}"><mjx-mi data-latex="\alpha"></mjx-mi></mjx-msub></mjx-math></mjx-container> sums to one.</p>"#,
    );
    assert_eq!(
        body,
        "The attention weight $\\alpha_{ij} = \\frac{e^{s_{ij}}}{\\sum_k e^{s_{ik}}}$ sums to one.\n"
    );
}

/// cnblogs.com turns MathJax on with a flag of its own and types `\(…\)`.
#[test]
fn a_loader_flag_counts_as_a_page_that_draws_typed_math() {
    let body = read(
        "<script>window.cb_enable_mathjax = true;</script>",
        r"<p>其中\(\theta_i \) (i = 0,1,2... n)为模型参数</p>",
    );
    assert_eq!(body, "其中$\\theta_i$ (i = 0,1,2... n)为模型参数\n");
}

/// zh.wikipedia.org serves bare MathML, its hat a combining mark.
#[test]
fn a_combining_hat_in_bare_mathml_is_a_hat() {
    let body = read(
        "",
        r#"<p>即将 <math class="mwe-math-element mwe-math-element-inline" xmlns="http://www.w3.org/1998/Math/MathML"><mrow data-mjx-texclass="ORD"><mstyle displaystyle="true" scriptlevel="0"><mover><mi>f</mi><mo stretchy="false">&#x0302;</mo></mover></mstyle></mrow></math> 通过逆变换</p>"#,
    );
    assert_eq!(body, "即将 $\\hat{f}$ 通过逆变换\n");
}

/// magazine.sebastianraschka.com and kipp.ly: Substack's formula block.
#[test]
fn a_substack_formula_block_is_display_math() {
    let body = read(
        "",
        r#"<p>we store is</p><div class="latex-rendered" data-component-name="Latex"><div class="pencraft"><span style="display:inline"> 2\cdot 2 \cdot n_\text{layers} \cdot n_\text{heads} \cdot d_\text{head}

</span></div></div>"#,
    );
    assert_eq!(
        body,
        "we store is\n\n$$\n2\\cdot 2 \\cdot n_{\\text{layers}} \\cdot n_{\\text{heads}} \\cdot d_{\\text{head}}\n$$\n"
    );
}

/// sander.ai types a subscript MathJax draws and KaTeX refuses.
#[test]
fn a_bare_accent_in_a_subscript_is_braced() {
    let body = read("", r"<p><d-math>\nabla_\tilde{\mathbf{x}} \log p</d-math></p>");
    assert_eq!(body, "$\\nabla_{\\tilde{\\mathbf{x}}} \\log p$\n");
}

/// mlg.eng.cam.ac.uk/blog/2024/01/20/flow-matching.html defines its macros in
/// the MathJax setup, numbers every equation and refers back to them.
const FLOW_HEAD: &str = r#"<script type="text/javascript">
    window.MathJax = {
        tex: {
            inlineMath: [['$', '$'], ['$$', '$$'], ['\\(', '\\)']],
            displayMath: [['$$', '$$'], ['\\[', '\\]']],
            packages: {'[+]': ['ams', 'newcommand']},
            tags: 'all',
            macros: {
                R: '\\mathbb{R}',
                E: '\\mathbb{E}',
                parens: ['\\left( #1 \\right)', 1]
            }
        }
    };
</script>"#;

const FLOW_ALIGN: &str = r"\[\begin{align}
\label{eq:changevar}
p_1(y) &amp;= q_0(\phi^{-1}(y)) \abs{\det\left[\frac{\partial \phi^{-1}}{\partial y}(y)\right]} \\
\label{eq:changevar-alt}
 &amp;= \frac{q_0(x)}{\abs{\det\left[\frac{\partial \phi}{\partial x}(x)\right]}} \quad \text{with } x = \phi^{-1}(y)
\end{align}\]";

const FLOW_REFERRING: &str =
    r"<p>the formulation in $\eqref{eq:changevar}$ or $\eqref{eq:changevar-alt}$ is preferred</p>";

#[test]
fn a_pages_own_macros_are_written_out() {
    let body = read(
        FLOW_HEAD,
        r"<p>with parameters $A \in \R^{d\times m}$, $B \in \R^{ m\times m}$ and $b \in \R^m$.</p>",
    );
    assert_eq!(
        body,
        "with parameters $A \\in \\mathbb{R}^{d\\times m}$, $B \\in \\mathbb{R}^{ m\\times m}$ and $b \\in \\mathbb{R}^m$.\n"
    );
}

#[test]
fn equations_keep_the_numbers_the_page_gave_them() {
    let body = read(FLOW_HEAD, &format!("{FLOW_ALIGN}{FLOW_REFERRING}"));
    assert!(body.contains("\\tag{1}"), "{body}");
    assert!(body.contains("\\tag{2}"), "{body}");
    assert!(body.contains("formulation in $(1)$ or $(2)$ is preferred"), "{body}");
}

/// The cases are eugeneyan.com's; an inner environment and a closing `\\`
/// must not move the numbers of what follows.
#[test]
fn an_inner_environment_does_not_shift_later_references() {
    let cases = r"\[\begin{align}
BP &amp;= \begin{cases} 1 &amp; \text{if } |p| &gt; |r| \\ e^{1-\frac{|r|}{|p|}} &amp; \text{otherwise} \end{cases} \label{eq:bp} \\
\end{align}\]";
    let body =
        read(FLOW_HEAD, &format!(r"{cases}{FLOW_ALIGN}<p>$\eqref{{eq:bp}}$</p>{FLOW_REFERRING}"));
    assert!(body.contains("\n\n$(1)$\n\n"), "{body}");
    assert!(body.contains("formulation in $(2)$ or $(3)$ is preferred"), "{body}");
    assert!(body.contains("\\tag{3}") && !body.contains("\\tag{4}"), "{body}");
}

/// dlmf.nist.gov/5.2 keeps its source only as `alttext`.
#[test]
fn mathml_alttext_is_the_source() {
    let body = read(
        "",
        r#"<p>Euler's integral <math class="ltx_Math" altimg="E1.png" alttext="\Gamma\left(z\right)=\int_{0}^{\infty}e^{-t}t^{z-1}\,\mathrm{d}t," display="inline"><mrow><mi href="./5.2#E1" mathvariant="normal" title="gamma function">Γ</mi><mo>⁡</mo><mrow><mo>(</mo><mi href="./5.1#t1.r4" title="complex variable">z</mi><mo>)</mo></mrow></mrow></math> converges</p>"#,
    );
    assert_eq!(
        body,
        "Euler's integral $\\Gamma\\left(z\\right)=\\int_{0}^{\\infty}e^{-t}t^{z-1}\\,\\mathrm{d}t,$ converges\n"
    );
}

/// TeX left as the text of `<math>`. No page showing this was at hand: the
/// formula is real, the element around it is built.
#[test]
fn tex_written_as_the_text_of_math_is_the_source() {
    let body = read("", r"<p>so <math>e^{i 2 \pi \xi_0 x}</math> holds</p>");
    assert_eq!(body, "so $e^{i 2 \\pi \\xi_0 x}$ holds\n");
}

/// A money amount is not an opening delimiter when nothing closes it nearby.
#[test]
fn a_lone_dollar_stays_text_however_long_the_paragraph() {
    for sentence in [
        "Many of the pretraining recipes were aspects I had picked up during my internship. ",
        "这一版模型的训练成本远低于上一代，推理速度也快了很多。",
    ] {
        let rest = sentence.repeat(60);
        let body = read(FLOW_HEAD, &format!("<p>It cost $50 million. {rest}</p>"));
        assert_eq!(body, format!("It cost \\$50 million. {}\n", rest.trim_end()));
    }
}

/// The same page's `split` equation tagged by its author, and a display formula
/// outside any environment, which `tags: 'all'` numbers. The expected numbers
/// are MathJax 3.2's for this order of formulas.
#[test]
fn tags_and_numbers_follow_the_pages_math_program() {
    let tagged = r"\[\begin{equation}
\tag{G-to-G}
\label{eq:g2g}
\begin{split}
p_0 = \mathcal{N}([-\mu, 0], I) \quad &amp; \text{and} \quad p_1 = \mathcal{N}([+\mu, 0], I)
\end{split}
\end{equation}\]";
    let body = read(
        FLOW_HEAD,
        &format!(
            r"<p>See $\eqref{{eq:changevar}}$, $\eqref{{eq:g2g}}$ and $\eqref{{eq:nowhere}}$.</p>\[\begin{{equation*}}
x \sim q_0
\end{{equation*}}\]{FLOW_ALIGN}\[\phi(x) = ax+b\]{tagged}\[p = \mathcal{{N}}(\mu, \sigma^2).\]"
        ),
    );
    assert!(body.starts_with("See $(1)$, $\\text{(G-to-G)}$ and $\\eqref{eq:nowhere}$."), "{body}");
    assert!(body.contains("ax+b \\tag{3}"), "{body}");
    assert!(body.contains("\\sigma^2). \\tag{4}"), "{body}");
    assert_eq!(body.matches("\\tag{").count(), 5, "{body}");
}

/// A tag named in a sentence is the page's text, not Markdown or HTML.
#[test]
fn a_tag_named_in_prose_is_escaped() {
    let tagged = r"\[\begin{equation}
\tag{*}
\label{eq:star}
x = 1
\end{equation}\]\[\begin{equation}
\tag{&lt;b&gt; $k$}
\label{eq:angle}
y = 2
\end{equation}\]";
    let body = read(
        FLOW_HEAD,
        &format!(
            r"<p>By \eqref{{eq:star}} and \eqref{{eq:star}}, not \ref{{eq:angle}}.</p>{tagged}"
        ),
    );
    assert!(body.starts_with("By (\\*) and (\\*), not \\<b> $k$."), "{body}");
}

/// A variant of an equation is often tagged after it, as 1′.
#[test]
fn a_tag_naming_another_equation_shows_its_number() {
    let equations = r"\[\begin{equation}
\label{one}
x = 1
\end{equation}\]\[\begin{equation}
\tag{\ref{one}$'$}
\label{prime}
x = 2
\end{equation}\]\[\begin{equation}
\tag{\ref{loop}}
\label{loop}
x = 3
\end{equation}\]";
    let body = read(
        FLOW_HEAD,
        &format!(r"<p>By \eqref{{prime}}, $\eqref{{prime}}$ and \eqref{{loop}}.</p>{equations}"),
    );
    assert!(body.starts_with("By (1$'$), $\\text{(1\\('\\))}$ and ("), "{body}");
    assert!(!body.contains('\u{3}'), "{body}");
}

/// A hostile page: a tag that names itself many times, and one naming a label
/// that is not there.
#[test]
fn a_tag_naming_itself_or_nothing_stays_small_and_escaped() {
    let again = r"\ref{a}".repeat(50);
    let equations = format!(
        r"\[\begin{{equation}}
\tag{{{again}}}
\label{{a}}
x = 1
\end{{equation}}\]\[\begin{{equation}}
\tag{{\ref{{&lt;b&gt;}}}}
\label{{lost}}
x = 2
\end{{equation}}\]"
    );
    let body = read(
        FLOW_HEAD,
        &format!(r"<p>By \eqref{{a}}, \eqref{{a}} and \eqref{{lost}}.</p>{equations}"),
    );
    assert!(body.len() < 4000, "{}", body.len());
    let sentence = body.lines().next().unwrap();
    assert!(sentence.contains(r"\<b>") && !sentence.contains("{<b>"), "{sentence}");
}
