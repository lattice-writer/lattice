//! A citation's card over its link in a PDF: a document built with hyperref
//! cites the fixture's `knuth1984`; the pointer resting on the citation link
//! opens the paper's card after its delay, leaving the link closes it, and
//! View in references goes to the list and back. A copy of the built PDF in
//! the project folder is a PDF from elsewhere: its card finds the same paper
//! by the reference list's own words. Papers the library lacks are offered
//! Add to Papers, which fills the sheet and writes nothing when cancelled.

use std::{path::Path, time::Duration};

use anyhow::Result;
use gpui::AsyncApp;
use serde_json::json;

use super::Steps;
use crate::{pdf::CitationContent, scenario::Run};

impl Run {
    pub(super) async fn pdf_citations(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let document = root.join("cite-check.tex");
        std::fs::write(
            &document,
            "\\documentclass{article}\n\\usepackage{hyperref}\n\\begin{document}\nAs \\cite{knuth1984} sets out.\n\\newpage\n\\bibliographystyle{plain}\n\\bibliography{references}\n\\end{document}\n",
        )?;
        self.open(cx, &document, Some(4))?;
        self.flushed(cx).await;
        // latexmk runs BibTeX and LaTeX again until the citation resolves.
        let (built, _) = self.build(cx).await?;
        let shown = self
            .wait_for(cx, Duration::from_secs(60), |shell, cx| {
                let shell = shell.read(cx);
                shell.live_document() == Some("cite-check.tex")
                    && shell.pdf().read(cx).page_count(cx) > 0
            })
            .await;
        let view = cx.update(|cx| self.shell.read(cx).pdf().read(cx).live_view().clone());
        let mut at = None;
        for _ in 0..50 {
            at = cx.update(|cx| view.read(cx).named_link_center("cite.knuth1984"));
            if at.is_some() {
                break;
            }
            self.real_time(cx, Duration::from_millis(200), "poll for link position")
                .await;
        }
        // The card's key and title; a paper found by its entry has no key.
        let work = |content: Option<&CitationContent>| {
            content.map(|content| match content {
                CitationContent::Work(work) => (work.key.clone(), work.title.clone()),
                CitationContent::Entry(entry) => (None, format!("entry: {entry}")),
            })
        };
        let card = |cx: &mut AsyncApp| cx.update(|cx| work(view.read(cx).citation_card()));
        let move_to = |cx: &mut AsyncApp, position: gpui::Point<gpui::Pixels>| {
            self.with_window(cx, move |_, window, cx| {
                window.dispatch_event(
                    gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                        position,
                        pressed_button: None,
                        modifiers: gpui::Modifiers::default(),
                    }),
                    cx,
                );
            })
        };
        let (mut early, mut opened, mut closed) = (None, None, None);
        if let Some(at) = at {
            move_to(cx, at)?;
            // Not before its 150 ms delay.
            self.real_time(cx, Duration::from_millis(80), "hover delay not yet elapsed")
                .await;
            early = card(cx);
            self.real_time(cx, Duration::from_millis(500), "hover delay opens card")
                .await;
            opened = card(cx);
            self.snapshot(cx, "pdf-citation-card").await;
            // Off the link and the card: it goes 180 ms later.
            move_to(cx, gpui::point(at.x, at.y + gpui::px(200.)))?;
            self.real_time(cx, Duration::from_millis(500), "leave delay closes card")
                .await;
            closed = card(cx);
        }
        steps.check(
            "PDF: resting on a citation link opens its entry's card after a moment, and leaving it closes the card",
            built
                && shown
                && at.is_some()
                && early.is_none()
                && opened == Some((Some("knuth1984".into()), "The TeXbook".into()))
                && closed.is_none(),
            json!({ "built": built, "shown": shown, "link": at.map(|at| format!("{at:?}")), "early": early, "opened": opened, "closed": closed }),
        );

        // The document's listeners: a pointer leaving the pages straight
        // from the link closes the card, and Escape closes it with the focus
        // off the PDF.
        let (mut left_open, mut left_closed, mut escape_open, mut escape_closed) =
            (None, None, None, None);
        let pages = cx.update(|cx| view.read(cx).pages_bounds());
        if let Some(at) = at {
            move_to(cx, at)?;
            self.real_time(cx, Duration::from_millis(500), "hover delay opens card")
                .await;
            left_open = card(cx);
            move_to(cx, gpui::point(pages.left() - gpui::px(4.), at.y))?;
            self.real_time(cx, Duration::from_millis(500), "leave delay closes card")
                .await;
            left_closed = card(cx);
            move_to(cx, at)?;
            self.real_time(cx, Duration::from_millis(500), "hover delay opens card")
                .await;
            escape_open = card(cx);
            self.with_window(cx, |_, window, cx| {
                window.blur(cx);
                window.dispatch_keystroke(gpui::Keystroke::parse("escape").expect("a key"), cx);
            })?;
            escape_closed = card(cx);
            move_to(cx, gpui::point(at.x, at.y + gpui::px(200.)))?;
        }
        steps.check(
            "PDF: a citation card closes when the pointer leaves the pages from its link, and on Escape without the PDF's focus",
            left_open.is_some() && left_closed.is_none() && escape_open.is_some() && escape_closed.is_none(),
            json!({ "left_open": left_open, "left_closed": left_closed, "escape_open": escape_open, "escape_closed": escape_closed }),
        );

        let (mut jumped_to, mut back_at) = (None, None);
        if let Some(at) = at {
            move_to(cx, at)?;
            self.real_time(cx, Duration::from_millis(500), "hover delay opens card")
                .await;
            if let Some(card) = cx.update(|cx| view.read(cx).citation_card_bounds()) {
                // View in references, at the card's lower right.
                let button =
                    gpui::point(card.right() - gpui::px(46.), card.bottom() - gpui::px(22.));
                move_to(cx, button)?;
                self.click_at(cx, button)?;
                self.flushed(cx).await;
                jumped_to = Some(cx.update(|cx| view.read(cx).current_page()));
                cx.update(|cx| view.update(cx, |view, cx| view.navigate(false, cx)));
                self.flushed(cx).await;
                back_at = Some(cx.update(|cx| view.read(cx).current_page()));
            }
        }
        steps.check(
            "PDF: View in references on a citation card goes to the list, and Back returns",
            jumped_to == Some(1) && back_at == Some(0),
            json!({ "jumped_to": jumped_to, "back_at": back_at }),
        );

        let copy = root.join("cite-copy.pdf");
        std::fs::copy(root.join("cite-check.pdf"), &copy)?;
        // The watcher's event for the new file reads an open tab's PDF again,
        // which drops a card about to open: let it pass before opening.
        let listed = self
            .wait_for(cx, Duration::from_secs(10), |shell, cx| {
                shell.read(cx).project().is_some_and(|project| {
                    let files = project.read(cx).files();
                    files.iter().any(|node| node.path == "cite-copy.pdf")
                })
            })
            .await;
        anyhow::ensure!(listed, "the project does not list the PDF's copy");
        // Not `open`: it wants an editor back, and a PDF opens in none.
        let path = copy.clone();
        self.with_window(cx, move |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.open_path(path, None, window, cx));
        })?;
        let mut found = None;
        for _ in 0..50 {
            found = cx.update(|cx| {
                let view = self
                    .shell
                    .read(cx)
                    .file_pdf_tabs()
                    .first()?
                    .read(cx)
                    .live_view()
                    .clone();
                let at = view.read(cx).named_link_center("cite.knuth1984")?;
                Some((view, at))
            });
            if found.is_some() {
                break;
            }
            self.real_time(cx, Duration::from_millis(200), "poll for link position")
                .await;
        }
        let mut foreign = None;
        if let Some((copied, at)) = &found {
            move_to(cx, *at)?;
            self.real_time(cx, Duration::from_millis(500), "hover delay opens card")
                .await;
            foreign = cx.update(|cx| work(copied.read(cx).citation_card()));
            self.snapshot(cx, "pdf-citation-card-project-file").await;
            move_to(cx, gpui::point(at.x, at.y + gpui::px(200.)))?;
            self.press(cx, 'w', true).await?;
        }
        steps.check(
            "PDF: a project PDF's citation card finds the library's paper by its reference entry",
            foreign == Some((None, "The TeXbook".into())),
            json!({ "link": found.is_some(), "card": foreign }),
        );
        std::fs::remove_file(&copy).ok();

        self.pdf_citation_add(cx, steps, root).await?;

        // main.tex built again takes the live PDF back.
        self.open(cx, &root.join("main.tex"), Some(1))?;
        self.flushed(cx).await;
        self.build(cx).await?;
        self.wait_for(cx, Duration::from_secs(20), |shell, cx| {
            shell.read(cx).live_document() == Some("main.tex")
        })
        .await;
        // main.tex taking the live PDF back leaves cite-check.tex in a root tab of its
        // own. Close it so later modules (manuscripts, dock) find only the PDFs
        // they open themselves.
        cx.update(|cx| {
            let workspace = self.shell.read(cx).workspace().clone();
            workspace.update(cx, |workspace, cx| {
                let tabs = ["cite-check.tex", "cite-add.tex"].map(crate::shell::views::root_pdf_id);
                workspace.close(&tabs, cx)
            });
        });
        self.flushed(cx).await;
        Ok(())
    }

    /// Add to Papers on the card of a paper the library lacks: an entry with
    /// an arXiv id, one with only a title, and one whose title cannot be
    /// told. Each fills Add papers, and Cancel leaves the bibliography as it
    /// was.
    async fn pdf_citation_add(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        root: &Path,
    ) -> Result<()> {
        let document = root.join("cite-add.tex");
        std::fs::write(
            &document,
            "\\documentclass{article}\n\\usepackage{hyperref}\n\\begin{document}\nSee \\cite{resnet}, \\cite{lecun} and \\cite{chat}.\n\\newpage\n\\begin{thebibliography}{9}\n\\bibitem{resnet} K. He, X. Zhang, S. Ren, and J. Sun. Deep residual learning for image recognition. arXiv:1512.03385, 2015.\n\\bibitem{lecun} Y. LeCun, B. Boser, J. S. Denker, D. Henderson, R. E. Howard, W. Hubbard, and L. D. Jackel. Backpropagation applied to handwritten zip code recognition. Neural computation, 1989.\n\\bibitem{chat} OpenAI. ChatGPT, 2023.\n\\end{thebibliography}\n\\end{document}\n",
        )?;
        self.open(cx, &document, Some(4))?;
        self.flushed(cx).await;
        let (built, _) = self.build(cx).await?;
        self.wait_for(cx, Duration::from_secs(60), |shell, cx| {
            let shell = shell.read(cx);
            shell.live_document() == Some("cite-add.tex") && shell.pdf().read(cx).page_count(cx) > 0
        })
        .await;
        let view = cx.update(|cx| self.shell.read(cx).pdf().read(cx).live_view().clone());
        let bibliography = std::fs::read(root.join("references.bib"))?;
        let mut filled = Vec::new();
        for link in ["cite.resnet", "cite.lecun", "cite.chat"] {
            let mut at = None;
            for _ in 0..50 {
                at = cx.update(|cx| view.read(cx).named_link_center(link));
                if at.is_some() {
                    break;
                }
                self.real_time(cx, Duration::from_millis(200), "poll for link position")
                    .await;
            }
            let Some(at) = at else {
                break;
            };
            self.with_window(cx, move |_, window, cx| {
                window.dispatch_event(
                    gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                        position: at,
                        pressed_button: None,
                        modifiers: gpui::Modifiers::default(),
                    }),
                    cx,
                );
            })?;
            self.real_time(cx, Duration::from_millis(500), "hover delay opens card")
                .await;
            self.snapshot(cx, "pdf-citation-card-add").await;
            cx.update(|cx| view.update(cx, |view, cx| view.add_cited_entry(cx)));
            self.flushed(cx).await;
            let Some(sheet) = cx.update(|cx| self.shell.read(cx).add_papers().cloned()) else {
                break;
            };
            filled.push(cx.update(|cx| sheet.read(cx).pasted_text(cx)));
            self.with_window(cx, move |_, window, cx| {
                sheet.update(cx, |sheet, cx| sheet.cancel(window, cx));
            })?;
            self.flushed(cx).await;
        }
        let kept = std::fs::read(root.join("references.bib"))? == bibliography;
        steps.check(
            "PDF: Add to Papers on a citation card fills Add papers with the entry's arXiv id, its title, or its own words, and Cancel writes nothing",
            built
                && filled
                    == [
                        "arXiv:1512.03385",
                        "Backpropagation applied to handwritten zip code recognition",
                        "OpenAI. ChatGPT, 2023.",
                    ]
                && kept,
            json!({ "built": built, "filled": filled, "bibliography_kept": kept }),
        );
        Ok(())
    }
}
