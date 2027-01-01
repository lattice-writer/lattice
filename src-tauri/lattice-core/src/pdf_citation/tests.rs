//! The approved ask: hovering a citation in any PDF shows the paper it cites,
//! or else the entry at the end, and nothing when the two cannot be told apart.
//! The samples are pages of published arXiv papers, one box per character as
//! the reader reads them.

use serde_json::Value;

use super::*;

struct Paper {
    data: Value,
    pages: Vec<(Vec<Glyph>, f32, f32)>,
}

fn number(value: &Value) -> f32 {
    value.as_f64().expect("a number") as f32
}

fn glyphs(value: &Value) -> Vec<Glyph> {
    let text = value["text"].as_str().expect("text");
    let boxes = value["boxes"].as_array().expect("boxes");
    text.chars()
        .zip(boxes.chunks(4))
        .map(|(ch, b)| Glyph {
            ch,
            x0: number(&b[0]),
            y0: number(&b[1]),
            x1: number(&b[2]),
            y1: number(&b[3]),
        })
        .collect()
}

fn paper(json: &str) -> Paper {
    let data: Value = serde_json::from_str(json).expect("fixture");
    let pages = data["pages"]
        .as_array()
        .expect("pages")
        .iter()
        .map(|page| (glyphs(page), number(&page["width"]), number(&page["height"])))
        .collect();
    Paper { data, pages }
}

impl Paper {
    /// The entry the sample's link `name` cites, read from `pages` onwards.
    fn entry(&self, name: &str, from: usize, to: Option<Landing>) -> Option<String> {
        let link = &self.data["links"][name];
        let rect = &link["link"];
        let pages: Vec<PageGlyphs> = self.pages[from..]
            .iter()
            .map(|(glyphs, width, height)| PageGlyphs { glyphs, width: *width, height: *height })
            .collect();
        let landing = to.unwrap_or_else(|| Landing {
            x: link["to"][0].as_f64().map(|x| x as f32),
            y: link["to"][1].as_f64().map(|y| y as f32),
        });
        cited_entry(
            &glyphs(link),
            (number(&rect[0]), number(&rect[1]), number(&rect[2]), number(&rect[3])),
            &pages,
            landing,
            &[],
        )
    }
}

const ATTENTION: &str = include_str!("fixtures/attention.json");
const RESNET: &str = include_str!("fixtures/resnet.json");
const BERT: &str = include_str!("fixtures/bert.json");
const CLIP: &str = include_str!("fixtures/clip.json");

const BAHDANAU: &str = "[2] Dzmitry Bahdanau, Kyunghyun Cho, and Yoshua Bengio. Neural machine \
    translation by jointly learning to align and translate. CoRR, abs/1409.0473, 2014.";
const DAI: &str = "Dai, A. M. and Le, Q. V. Semi-supervised sequence learning. In Advances in \
    neural information processing systems, pp. 3079–3087, 2015.";

#[test]
fn a_numbered_single_column_entry_is_cut_at_the_link() {
    let entry = paper(ATTENTION).entry("2", 0, None);
    assert_eq!(entry.as_deref(), Some(BAHDANAU));
}

#[test]
fn two_column_entries_stay_in_their_own_column() {
    let resnet = paper(RESNET);
    assert_eq!(
        resnet.entry("22", 0, None).as_deref(),
        Some(
            "[22] Y. LeCun, B. Boser, J. S. Denker, D. Henderson, R. E. Howard, W. Hubbard, and \
             L. D. Jackel. Backpropagation applied to handwritten zip code recognition. Neural \
             computation, 1989."
        )
    );
    assert_eq!(
        resnet.entry("32", 0, None).as_deref(),
        Some(
            "[32] S. Ren, K. He, R. Girshick, and J. Sun. Faster R-CNN: Towards real-time object \
             detection with region proposal networks. In NIPS, 2015."
        )
    );
}

#[test]
fn an_author_year_entry_agrees_with_the_name_and_year_around_the_link() {
    let entry = paper(BERT).entry("peters", 0, None);
    assert_eq!(
        entry.as_deref(),
        Some(
            "Matthew Peters, Mark Neumann, Mohit Iyyer, Matt Gardner, Christopher Clark, Kenton \
             Lee, and Luke Zettlemoyer. 2018a. Deep contextualized word representations. In NAACL."
        )
    );
}

#[test]
fn an_entry_running_onto_the_next_page_is_whole() {
    let entry = paper(BERT).entry("wang", 0, None);
    assert_eq!(
        entry.as_deref(),
        Some(
            "Alex Wang, Amanpreet Singh, Julian Michael, Felix Hill, Omer Levy, and Samuel \
             Bowman. 2018a. Glue: A multi-task benchmark and analysis platform for natural \
             language understanding. In Proceedings of the 2018 EMNLP Workshop BlackboxNLP: \
             Analyzing and Interpreting Neural Networks for NLP, pages 353–355."
        )
    );
}

#[test]
fn a_link_to_the_page_alone_finds_the_one_entry_that_agrees() {
    let entry = paper(CLIP).entry("dai", 0, None);
    assert_eq!(entry.as_deref(), Some(DAI));
}

#[test]
fn no_entry_is_given_where_none_agrees_with_the_link() {
    // The page after the landing one lists [5] onwards: nothing there is [2].
    let elsewhere = Landing { x: Some(113.), y: Some(75.) };
    assert_eq!(paper(ATTENTION).entry("2", 1, Some(elsewhere)), None);
}

fn listed(title: &str, authors: &str, year: &str) -> PaperSummary {
    PaperSummary {
        arxiv_id: String::new(),
        doi: None,
        url: None,
        title: title.into(),
        title_latex: None,
        title_source: None,
        authors: authors.into(),
        year: Some(year.into()),
        venue: None,
        citation_key: None,
        has_full_text: false,
        has_blog: false,
        has_local_pdf: false,
        local_only: false,
        asset_paths: Vec::new(),
        citation_health: None,
        added_at: None,
    }
}

#[test]
fn an_arxiv_id_names_the_paper_whatever_its_title_reads() {
    let mut bahdanau = listed("Alignment and translation", "Bahdanau, Dzmitry", "2015");
    bahdanau.arxiv_id = "1409.0473v7".into();
    let other = listed("Layer normalization", "Ba, Jimmy Lei", "2016");
    assert_eq!(cited_paper(BAHDANAU, &[other, bahdanau]), Some(1));
}

#[test]
fn a_doi_names_the_paper() {
    let entry = "He, K., Zhang, X., Ren, S., & Sun, J. (2016). Deep residual learning for image \
        recognition. In CVPR, 770–778. https://doi.org/10.1109/CVPR.2016.90";
    let mut he = listed("ResNet", "He, Kaiming", "2016");
    he.doi = Some("10.1109/cvpr.2016.90".into());
    assert_eq!(cited_paper(entry, &[he]), Some(0));
}

#[test]
fn a_title_with_its_first_author_names_the_paper() {
    let dai = listed("Semi-supervised Sequence Learning", "Dai, Andrew M. and Le, Quoc V.", "2015");
    assert_eq!(cited_paper(DAI, &[dai]), Some(0));
}

#[test]
fn the_same_title_by_another_author_is_another_paper() {
    let entry = "[34] B. D. Ripley. Pattern recognition and neural networks. Cambridge \
        university press, 1996.";
    let namesake =
        listed("Pattern recognition and neural networks", "Bishop, Christopher M.", "1996");
    assert_eq!(cited_paper(entry, &[namesake]), None);
}

#[test]
fn a_paper_under_the_same_key_with_another_title_is_not_the_one_cited() {
    let mut namesake = listed(
        "Document embedding with paragraph vectors",
        "Dai, Andrew M. and Olah, Christopher",
        "2015",
    );
    namesake.citation_key = Some("dai2015".into());
    assert_eq!(cited_paper(DAI, &[namesake]), None);
}

#[test]
fn the_year_only_chooses_between_several_and_never_rules_one_out() {
    let title = "Semi-supervised sequence learning";
    let early = listed(title, "Dai, Andrew M.", "2014");
    let published = listed(title, "Dai, Andrew M.", "2015");
    assert_eq!(cited_paper(DAI, &[early.clone(), published]), Some(1));
    assert_eq!(cited_paper(DAI, &[early]), Some(0));
}

// "有 arXiv 编号或 DOI 就填编号，否则填题名，题名认不准就填整条原文让人改。"

#[test]
fn add_papers_is_filled_with_the_identifier_an_entry_writes() {
    assert_eq!(add_seed(BAHDANAU), "arXiv:1409.0473");
    let entry = "He, K., Zhang, X., Ren, S., & Sun, J. (2016). Deep residual learning for image \
        recognition. In CVPR, 770–778. https://doi.org/10.1109/CVPR.2016.90";
    assert_eq!(add_seed(entry), "10.1109/cvpr.2016.90");
}

#[test]
fn an_entry_without_an_identifier_gives_its_title() {
    for (entry, title) in [
        (DAI, "Semi-supervised sequence learning"),
        (
            "[22] Y. LeCun, B. Boser, J. S. Denker, D. Henderson, R. E. Howard, W. Hubbard, and \
             L. D. Jackel. Backpropagation applied to handwritten zip code recognition. Neural \
             computation, 1989.",
            "Backpropagation applied to handwritten zip code recognition",
        ),
        (
            "Matthew Peters, Mark Neumann, Mohit Iyyer, Matt Gardner, Christopher Clark, Kenton \
             Lee, and Luke Zettlemoyer. 2018a. Deep contextualized word representations. In NAACL.",
            "Deep contextualized word representations",
        ),
        (
            "He, K., Zhang, X., Ren, S., & Sun, J. (2016). Deep residual learning for image \
             recognition. In CVPR, 770–778.",
            "Deep residual learning for image recognition",
        ),
        (
            "[1] K. He, X. Zhang, S. Ren, and J. Sun, “Deep residual learning for image \
             recognition,” in CVPR, 2016.",
            "Deep residual learning for image recognition",
        ),
    ] {
        assert_eq!(add_seed(entry), title, "{entry}");
    }
}

#[test]
fn an_entry_whose_title_cannot_be_told_apart_is_given_whole() {
    // One word could be anything, and a web address is no venue to skip.
    assert_eq!(
        add_seed("[35] OpenAI. ChatGPT. https://openai.com/blog/chatgpt/, 2023. 1, 2"),
        "OpenAI. ChatGPT. https://openai.com/blog/chatgpt/, 2023. 1, 2"
    );
    // Authors and title run on with commas alone, in a style that only fonts
    // tell apart.
    let entry = "[7] J. Devlin, M.-W. Chang, K. Lee, K. Toutanova, BERT: pre-training of deep \
        bidirectional transformers for language understanding, in NAACL, 2019.";
    assert_eq!(add_seed(entry), entry.trim_start_matches("[7] "));
}

#[test]
fn a_doi_broken_over_a_line_is_not_filled_in_cut_short() {
    let entry = "He, K., Zhang, X., Ren, S., & Sun, J. (2016). Deep residual learning for image \
        recognition. In CVPR, 770–778. https://doi.org/10.1109/CVPR. 2016.90";
    assert_eq!(add_seed(entry), "Deep residual learning for image recognition");
}
