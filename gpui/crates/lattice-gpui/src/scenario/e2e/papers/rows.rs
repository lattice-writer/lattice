//! The Papers list's rows at every panel width (`papers/row.rs`): the user's
//! report was that a long venue drew under the row's actions, so the copy
//! icon opened the link instead. With a long title and venue, an ordinary
//! one, no venue and a Chinese paper in the library, the panel's divider is
//! dragged to each width, the pointer rests on each row, and nothing drawn in
//! the row may overlap anything else; then the copy action is pressed where it
//! is drawn (in the ⋯ menu when the row is too narrow for it) and the
//! clipboard must hold the key. A maximised panel is checked as a table, and
//! with a paper's details open, where the list is too narrow for one.
//! `LATTICE_E2E_SHOTS=DIR` saves the looks.

#![cfg(target_os = "macos")]

use std::{path::Path, time::Duration};

use anyhow::{Context as _, Result};
use gpui::{AsyncApp, Bounds, ClipboardItem, Entity, Keystroke, Pixels, Point, point, px};
use serde_json::{Value, json};
use trellis::model::LayoutNode;

use super::super::Steps;
use crate::{
    papers::{PapersPanel, model::paper_key},
    scenario::Run,
};

const LONG_KEY: &str = "devlin2019bertPretrainingDeepBidirectionalTransformers";
const KEYS: [&str; 4] = [
    LONG_KEY,
    "dosovitskiy2021image",
    "liu2019roberta",
    "ma2016deepLearning",
];
const ENTRIES: &str = r#"
@inproceedings{devlin2019bertPretrainingDeepBidirectionalTransformers,
  title = {{BERT}: Pre-training of Deep Bidirectional Transformers for Language Understanding},
  author = {Devlin, Jacob and Chang, Ming-Wei and Lee, Kenton and Toutanova, Kristina},
  booktitle = {Proceedings of the 2019 Conference of the North {A}merican Chapter of the Association for Computational Linguistics: Human Language Technologies, Volume 1 (Long and Short Papers)},
  year = {2019},
  url = {https://aclanthology.org/N19-1423/}
}

@inproceedings{dosovitskiy2021image,
  title = {An Image is Worth 16x16 Words: Transformers for Image Recognition at Scale},
  author = {Dosovitskiy, Alexey and Beyer, Lucas and Kolesnikov, Alexander},
  booktitle = {International Conference on Learning Representations},
  year = {2021},
  url = {https://openreview.net/forum?id=YicbFdNTTy}
}

@misc{liu2019roberta,
  title = {{RoBERTa}: A Robustly Optimized {BERT} Pretraining Approach},
  author = {Liu, Yinhan and Ott, Myle and Goyal, Naman},
  year = {2019},
  url = {https://arxiv.org/abs/1907.11692}
}

@article{ma2016deepLearning,
  title = {大数据与深度学习综述},
  author = {马世龙 and 乌尼日其其格 and 李小平},
  journal = {智能系统学报},
  year = {2016},
  url = {https://doi.org/10.11992/tis.201611021}
}
"#;

/// The panel widths each tier of the row is checked at, both sides of every
/// boundary, from the panel's least width (180px).
const WIDTHS: [f32; 10] = [180., 209., 211., 260., 299., 301., 366., 459., 461., 620.];

type Parts = Vec<(String, Bounds<Pixels>)>;

impl Run {
    pub(super) async fn paper_rows(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let bibliography = root.join("references.bib");
        let original = std::fs::read_to_string(&bibliography)
            .context("the e2e project needs references.bib")?;
        std::fs::write(&bibliography, format!("{original}{ENTRIES}"))?;
        let layout = cx.update(|cx| self.shell.read(cx).document(cx));
        let size = self.with_window(cx, |_, window, _| window.viewport_size())?;
        let outcome = self.paper_rows_steps(cx, steps).await;
        // The steps after this one run in the window they were written for.
        self.resize_to(cx, size.width.into(), size.height.into())
            .await?;
        self.with_window(cx, |shell, _, cx| {
            shell.update(cx, |shell, cx| {
                shell.engine_do(cx, |engine| engine.set_document(layout, false))
            })
        })?;
        std::fs::write(&bibliography, &original)?;
        self.wait_for(cx, Duration::from_secs(10), |shell, cx| {
            shell
                .update(cx, |shell, cx| shell.open_editor(&bibliography, cx))
                .is_none_or(|editor| editor.read(cx).editor().read(cx).text(cx) == original)
        })
        .await;
        outcome
    }

    async fn paper_rows_steps(&self, cx: &mut AsyncApp, steps: &mut Steps) -> Result<()> {
        lattice_ui::parity::enable();
        let papers = cx.update(|cx| self.shell.read(cx).papers().clone());
        self.resize_to(cx, 1500., 900.).await?;
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.show_view("papers", false, window, cx);
                // Alone in its column, Papers goes as narrow as its own
                // minimum; the Project panel's is wider.
                shell.engine_do(cx, |engine| engine.close("project"));
                shell.engine_do(cx, |engine| engine.close("agent"));
            })
        })?;
        let listed = self
            .wait_for(cx, Duration::from_secs(20), |_, cx| {
                let panel = papers.read(cx);
                KEYS.iter().all(|key| {
                    panel
                        .papers
                        .iter()
                        .any(|paper| paper.citation_key.as_deref() == Some(*key))
                }) && panel.uses_known()
            })
            .await;
        steps.check("the rows' library is listed", listed, json!({}));
        if !listed {
            return Ok(());
        }
        self.flushed(cx).await;

        for target in WIDTHS {
            let width = self.paper_panel_width(cx, &papers, target).await?;
            let mut faults = Vec::new();
            for key in KEYS {
                let parts = self.paper_row_parts(cx, &papers, key).await?;
                let row = self.paper_row(cx, &papers, key)?;
                faults.extend(row_faults(key, width, row, &parts));
                if key == LONG_KEY {
                    self.papers_shot(cx, &format!("rows-{target:03.0}")).await;
                    let copied = self.paper_copy_pressed(cx, &parts).await?;
                    if copied.as_deref() != Some(LONG_KEY) {
                        faults.push(json!({ "copy": copied, "parts": names(&parts) }));
                    }
                }
            }
            let reached = (width - target).abs() <= 1.;
            steps.check(
                &format!("at a {target:.0}px panel no row's parts overlap and Copy copies"),
                reached && faults.is_empty(),
                json!({ "width": width, "faults": faults }),
            );
        }
        self.paper_rows_wide(cx, steps, &papers).await
    }

    async fn paper_rows_wide(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        papers: &Entity<PapersPanel>,
    ) -> Result<()> {
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.show_view("papers", true, window, cx);
                shell.run_trellis(trellis::runtime::keymap::Command::FrameToggle, cx);
            })
        })?;
        for (window, selected, look) in [
            (1500., false, "table"),
            (1500., true, "table-details"),
            (1100., false, "table-narrow"),
            (1100., true, "two-line-details"),
        ] {
            self.resize_to(cx, window, 900.).await?;
            cx.update(|cx| {
                papers.update(cx, |panel, cx| {
                    let paper = panel
                        .papers
                        .iter()
                        .find(|paper| paper.citation_key.as_deref() == Some(LONG_KEY));
                    panel.select(paper.filter(|_| selected).map(paper_key), cx)
                })
            });
            // The maximised frame eases to its size.
            self.real_time(cx, Duration::from_millis(600), "maximised panel settles")
                .await;
            let width = cx.update(|cx| papers.read(cx).width);
            let mut faults = Vec::new();
            for key in KEYS {
                let parts = self.paper_row_parts(cx, papers, key).await?;
                // The selected row leaves its actions to the inspector until
                // the pointer is on it, which it is here.
                let row = self.paper_row(cx, papers, key)?;
                faults.extend(row_faults(key, width, row, &parts));
                if key == LONG_KEY {
                    // With the details open beside it, the narrow window's
                    // list is under 840px.
                    let table = parts.iter().any(|(part, _)| part == "table");
                    if table == (look == "two-line-details") {
                        faults.push(json!({ "table": table }));
                    }
                    let title = find(&parts, "title");
                    if title.is_none_or(|title| title.size.width < px(120.)) {
                        faults.push(json!({ "title": format!("{title:?}") }));
                    }
                    if let (Some(title), Some(head)) = (title, region("papers-head-title"))
                        && (head.left() - title.left()).abs() > px(1.)
                    {
                        faults.push(json!({
                            "head": f32::from(head.left()),
                            "title": f32::from(title.left()),
                        }));
                    }
                    self.papers_shot(cx, &format!("rows-{look}")).await;
                    let copied = self.paper_copy_pressed(cx, &parts).await?;
                    if copied.as_deref() != Some(LONG_KEY) {
                        faults.push(json!({ "copy": copied, "parts": names(&parts) }));
                    }
                }
            }
            steps.check(
                &format!("maximised, {look}: every title shows and no row's parts overlap"),
                faults.is_empty(),
                json!({ "width": width, "faults": faults }),
            );
        }
        cx.update(|cx| papers.update(cx, |panel, cx| panel.select(None, cx)));
        self.with_window(cx, |shell, _, cx| {
            shell.update(cx, |shell, cx| {
                shell.run_trellis(trellis::runtime::keymap::Command::FrameToggle, cx)
            })
        })?;
        Ok(())
    }

    /// Size the Papers panel's column so the panel is `target` wide, as a
    /// drag of its divider leaves it, or as near as the dock lets it be;
    /// returns its width.
    async fn paper_panel_width(
        &self,
        cx: &mut AsyncApp,
        papers: &Entity<PapersPanel>,
        target: f32,
    ) -> Result<f32> {
        // The column's share of the window; the panel is the column less its
        // gutter, which the first measure tells.
        let mut column = None;
        for _ in 0..4 {
            let width = cx.update(|cx| papers.read(cx).width);
            let asked = column;
            column = Some(self.with_window(cx, move |shell, window, cx| {
                let wide = f64::from(f32::from(window.viewport_size().width));
                shell.update(cx, |shell, cx| {
                    let mut doc = shell.document(cx);
                    let mut share = 0.;
                    if let Some(LayoutNode::Split(row)) = &mut doc.root {
                        let from = asked.unwrap_or(f64::from(width) / wide);
                        share = (from + f64::from(target - width) / wide).clamp(0.02, 0.9);
                        reweigh(&mut row.weights, 0, share);
                    }
                    shell.engine_do(cx, |engine| engine.set_document(doc, false));
                    share
                })
            })?);
            self.paper_redraw(cx).await?;
            if (cx.update(|cx| papers.read(cx).width) - target).abs() <= 1. {
                break;
            }
        }
        Ok(cx.update(|cx| papers.read(cx).width))
    }

    fn paper_row(
        &self,
        cx: &mut AsyncApp,
        papers: &Entity<PapersPanel>,
        key: &str,
    ) -> Result<Bounds<Pixels>> {
        cx.update(|cx| {
            let panel = papers.read(cx);
            let paper = panel
                .papers
                .iter()
                .find(|paper| paper.citation_key.as_deref() == Some(key))?;
            panel.row_bounds(&paper.title, cx)
        })
        .with_context(|| format!("{key}'s row is laid out"))
    }

    /// What `key`'s row draws with the pointer on it.
    async fn paper_row_parts(
        &self,
        cx: &mut AsyncApp,
        papers: &Entity<PapersPanel>,
        key: &str,
    ) -> Result<Parts> {
        // The panel eases to a new size; the row is measured where it rests.
        self.real_time(cx, Duration::from_millis(300), "panel eases to width")
            .await;
        self.paper_redraw(cx).await?;
        let row = self.paper_row(cx, papers, key)?;
        // In the row's bottom padding: clear of every control, and low enough
        // that the row's tooltip opens under the row rather than over it.
        let at = point(row.left() + px(40.), row.bottom() - px(3.));
        self.hover_at(cx, at).await?;
        // The actions fade in on the fast tier; the row's tooltip, which
        // would cover them in a picture, waits longer.
        self.real_time(cx, Duration::from_millis(200), "row actions fade in")
            .await;
        self.paper_redraw(cx).await?;
        let prefix = format!("papers/row/{key}/");
        Ok(lattice_ui::parity::regions()
            .into_iter()
            .filter_map(|(name, region)| {
                Some((name.strip_prefix(&prefix)?.to_string(), region.bounds?))
            })
            .collect())
    }

    async fn paper_redraw(&self, cx: &mut AsyncApp) -> Result<()> {
        lattice_ui::parity::forget("papers/row/");
        lattice_ui::parity::forget("papers-head-");
        let papers = cx.update(|cx| self.shell.read(cx).papers().clone());
        for _ in 0..2 {
            self.with_window(cx, |_, window, cx| {
                papers.update(cx, |_, cx| cx.notify());
                window.refresh();
                let _ = window.draw(cx);
            })?;
            self.frame_after_input(cx).await?;
        }
        Ok(())
    }

    /// Press Copy where the row draws it, or through its ⋯ menu; what the
    /// clipboard then holds.
    async fn paper_copy_pressed(&self, cx: &mut AsyncApp, parts: &Parts) -> Result<Option<String>> {
        cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string("nothing".into())));
        let centre = |name: &str| find(parts, name).map(|part| part.center());
        if let Some(at) = centre("copy") {
            self.click_at(cx, at)?;
        } else if let Some(at) = centre("more") {
            self.paper_pick_first(cx, at).await?;
        }
        self.flushed(cx).await;
        Ok(cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text())))
    }

    async fn paper_pick_first(&self, cx: &mut AsyncApp, more: Point<Pixels>) -> Result<()> {
        self.click_at(cx, more)?;
        self.real_time(cx, Duration::from_millis(300), "row menu opens")
            .await;
        self.papers_shot(cx, "rows-menu").await;
        for key in ["down", "enter"] {
            let keystroke = Keystroke::parse(key).map_err(|error| anyhow::anyhow!("{error}"))?;
            self.with_window(cx, move |_, window, cx| {
                window.dispatch_keystroke(keystroke, cx);
            })?;
            self.frame_after_input(cx).await?;
        }
        Ok(())
    }
}

fn region(name: &str) -> Option<Bounds<Pixels>> {
    lattice_ui::parity::regions().get(name)?.bounds
}

fn find(parts: &Parts, name: &str) -> Option<Bounds<Pixels>> {
    parts
        .iter()
        .find(|(part, _)| part == name)
        .map(|(_, bounds)| *bounds)
}

fn names(parts: &Parts) -> Vec<&str> {
    parts.iter().map(|(name, _)| name.as_str()).collect()
}

/// Give `weights[ix]` the share `to` and the rest what is left, in their
/// proportions.
fn reweigh(weights: &mut [f64], ix: usize, to: f64) {
    let rest: f64 = 1. - weights[ix];
    for (i, weight) in weights.iter_mut().enumerate() {
        *weight = if i == ix {
            to
        } else {
            *weight * (1. - to) / rest
        };
    }
}

/// Every pair of parts that share area, every part that leaves its row, and
/// the actions a row of this width should or should not have.
fn row_faults(key: &str, width: f32, row: Bounds<Pixels>, parts: &Parts) -> Vec<Value> {
    let mut faults = Vec::new();
    let span = |b: &Bounds<Pixels>| {
        [
            f32::from(b.left()),
            f32::from(b.top()),
            f32::from(b.right()),
            f32::from(b.bottom()),
        ]
    };
    // A part laid out with no width draws nothing.
    let drawn: Vec<_> = parts
        .iter()
        // "table" marks a table row's title column, which holds other parts.
        .filter(|(part, bounds)| part != "table" && bounds.size.width > px(0.5))
        .collect();
    for (ix, (name, a)) in drawn.iter().enumerate() {
        // Pushed past an edge it overlaps nothing and is still not to be read.
        if a.left() < row.left() - px(0.5) || a.right() > row.right() + px(0.5) {
            faults.push(json!({ "paper": key, "outside": name, "a": span(a), "row": span(&row) }));
        }
        for (other, b) in &drawn[ix + 1..] {
            let [al, at, ar, ab] = span(a);
            let [bl, bt, br, bb] = span(b);
            if ar.min(br) - al.max(bl) > 0.5 && ab.min(bb) - at.max(bt) > 0.5 {
                faults.push(
                    json!({ "paper": key, "overlap": [name, other], "a": span(a), "b": span(b) }),
                );
            }
        }
    }
    let has = |name: &str| drawn.iter().any(|(part, _)| part == name);
    // The panel's own width, on the two-line rows alone: a table's title
    // column keeps four icons.
    let table = parts.iter().any(|(part, _)| part == "table");
    if !table && key == LONG_KEY {
        let expected: &[&str] = if width >= 300. {
            &["copy", "link", "edit", "remove"]
        } else if width >= 210. {
            &["copy", "more"]
        } else {
            &["more"]
        };
        for name in ["copy", "link", "edit", "remove", "more"] {
            if has(name) != expected.contains(&name) {
                faults.push(json!({ "paper": key, "actions": names(parts), "expected": expected }));
                break;
            }
        }
    }
    if !has("year") {
        faults.push(json!({ "paper": key, "year": "missing", "parts": names(parts) }));
    }
    faults
}
