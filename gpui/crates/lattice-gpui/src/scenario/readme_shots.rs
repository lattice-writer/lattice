//! `readme-shots`: stages each README screenshot in the native English UI
//! (`scripts/readme-shots.mjs`).
//!
//! `LATTICE_README_SHOT` names the shot: `hero-light`, `hero-dark`, `review`,
//! `papers`, `collab`, `formats`, or `history`.
//! `LATTICE_SHOT_OUT` names the PNG path; `LATTICE_APPEARANCE` fixes light or
//! dark at startup (`app.rs`).
//!
//! Shots that display a WKWebView island (`papers` and `formats`) capture the
//! composited macOS window via `screencapture -x -o -l<window>`, because
//! GPUI's `render_to_image` draws only GPUI's Metal scene and omits native
//! webviews. Pure-GPUI shots use `Run::capture`.

use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail};
use gpui::AsyncApp;
use lattice_core::overleaf_rt::ot::insert;
use serde_json::{Value, json};

use super::{
    Run,
    overleaf_mock::{self, MockOverleaf},
    sleep,
};
use crate::{
    editor_panel::DocumentView,
    native,
    overleaf::{ChannelStatus, collab::CollabTab},
    papers::reader::ReaderView,
};

const SIDEBAR_WIDTH: f32 = 310.;

/// UTF-16 code unit offset of `needle` in `text`.
fn utf16_offset(text: &str, needle: &str) -> Option<i64> {
    let byte = text.find(needle)?;
    Some(text[..byte].encode_utf16().count() as i64)
}

impl Run {
    pub(super) async fn readme_shots(&self, cx: &mut AsyncApp) -> Result<Value> {
        let shot = std::env::var("LATTICE_README_SHOT").unwrap_or_else(|_| "hero-light".into());
        let out = std::env::var("LATTICE_SHOT_OUT").unwrap_or_else(|_| format!("{shot}.png"));

        cx.update(|cx| {
            crate::settings::update_appearance(cx, |appearance| {
                appearance.translucency = lattice_settings::Translucency::Off;
                appearance.interface_language = lattice_settings::InterfaceLanguage::En;
            });
        });

        native::order_front(self.native(cx)?);
        let pdf_shown = self.wait_for_pdf(cx).await;
        self.with_window(cx, |shell, _, cx| {
            shell.update(cx, |shell, cx| {
                shell.set_view_width("project", SIDEBAR_WIDTH, cx)
            });
            let build = shell.read(cx).build_panel().clone();
            build.update(cx, |build, cx| {
                build.stage_succeeded(Duration::from_millis(1200), cx)
            });
        })?;

        let mut needs_composited = false;
        let _mock = match shot.as_str() {
            "hero-light" | "hero-dark" => {
                self.readme_hero(cx).await?;
                None
            }
            "review" => {
                self.readme_review(cx).await?;
                None
            }
            "papers" => {
                needs_composited = true;
                self.readme_papers(cx).await?;
                None
            }
            "collab" => Some(self.readme_collab(cx).await?),
            "formats" => {
                needs_composited = true;
                self.readme_formats(cx).await?;
                None
            }
            "history" => {
                self.readme_history(cx).await?;
                None
            }
            other => bail!("unknown LATTICE_README_SHOT: {other}"),
        };

        self.park_pointer(cx)?;
        sleep(cx, Duration::from_millis(1800)).await;

        if needs_composited {
            // Draw GPUI's own frames first so PDFium pages and native layout
            // settle before asking WindowServer for the composited window.
            self.capture(cx, &out).await?;
            native::order_front(self.native(cx)?);
            sleep(cx, Duration::from_millis(700)).await;
            let number = native::window_number(self.native(cx)?);
            let status = std::process::Command::new("screencapture")
                .args(["-x", "-o", &format!("-l{number}"), &out])
                .status()
                .context("screencapture for island shot")?;
            if !status.success() {
                bail!("screencapture failed ({status}); island shots need an unlocked screen");
            }
        } else {
            self.capture(cx, &out).await?;
        }

        Ok(json!({
            "shot": shot,
            "png": out,
            "pdf_shown": pdf_shown,
            "composited": needs_composited,
        }))
    }

    async fn readme_hero(&self, cx: &mut AsyncApp) -> Result<()> {
        let root = self.root(cx).await?;
        let _ = self.open(cx, &root.join("main.tex"), Some(23))?;
        self.with_window(cx, |_, window, cx| window.blur(cx))?;
        Ok(())
    }

    async fn readme_review(&self, cx: &mut AsyncApp) -> Result<()> {
        let root = self.root(cx).await?;
        let _ = self.open(cx, &root.join("main.tex"), Some(23))?;
        let loaded = self
            .wait_for(cx, Duration::from_secs(15), |_, cx| {
                crate::annotations::store::try_store(cx)
                    .is_some_and(|store| store.read(cx).loaded(&root))
            })
            .await;
        if !loaded {
            bail!("annotations store did not load .research/annotations.json");
        }
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_annotations(window, cx);
                shell
                    .annotation_rounds()
                    .update(cx, |rounds, cx| rounds.open_review("ann-1", cx));
            });
            window.blur(cx);
        })?;
        sleep(cx, Duration::from_millis(800)).await;
        Ok(())
    }

    async fn readme_papers(&self, cx: &mut AsyncApp) -> Result<()> {
        let papers = cx.update(|cx| self.shell.read(cx).papers().clone());
        let found = self
            .wait_for(cx, Duration::from_secs(15), |_, cx| {
                papers.read(cx).papers.iter().any(|p| {
                    p.citation_key.as_deref() == Some("vaswani2017attention") && p.has_full_text
                })
            })
            .await;
        if !found {
            bail!("vaswani2017attention did not load in Papers panel");
        }
        let paper = cx
            .update(|cx| {
                papers
                    .read(cx)
                    .papers
                    .iter()
                    .find(|p| p.citation_key.as_deref() == Some("vaswani2017attention"))
                    .cloned()
            })
            .ok_or_else(|| anyhow!("vaswani2017attention missing"))?;
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.open_reader(paper, window, cx));
        })?;
        let drawn = self
            .wait_for(cx, Duration::from_secs(30), |shell, cx| {
                let shell = shell.read(cx);
                shell
                    .front_reader_panel(cx)
                    .filter(|reader| reader.read(cx).view() == ReaderView::FullText)
                    .and_then(|reader| reader.read(cx).editor().cloned())
                    .and_then(|editor| editor.read(cx).markdown_document().cloned())
                    .is_some_and(|doc| doc.read(cx).is_drawn())
            })
            .await;
        if !drawn {
            bail!("paper reader did not finish drawing");
        }
        self.with_window(cx, |_, window, cx| window.blur(cx))?;
        Ok(())
    }

    async fn readme_collab(&self, cx: &mut AsyncApp) -> Result<MockOverleaf> {
        let root = self.root(cx).await?;
        let main_path = root.join("main.tex");
        let main_text = std::fs::read_to_string(&main_path).context("read main.tex")?;
        let bib_text =
            std::fs::read_to_string(root.join("references.bib")).context("read references.bib")?;

        let mock = MockOverleaf::start(&[
            ("main.tex", main_text.as_str()),
            ("references.bib", bib_text.as_str()),
        ])
        .context("start Overleaf stand-in")?;
        mock.enable_realtime();

        let scratch =
            std::env::temp_dir().join(format!("lattice-readme-overleaf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        cx.update(|cx| {
            crate::overleaf::use_stand_in_for_scenario(mock.base.clone(), scratch);
        });

        let config_dir = crate::overleaf::config_dir();
        let logins = lattice_core::overleaf::LoginAttempts::default();
        lattice_core::overleaf::store_session_cookie(
            &config_dir,
            &mock.base,
            overleaf_mock::SESSION,
            &logins,
            0,
        )
        .map_err(|e| anyhow!("store mock Overleaf session: {e}"))?;
        lattice_core::overleaf::adopt_project(
            &config_dir,
            overleaf_mock::PROJECT_ID,
            "Understanding Attention",
            &root,
            Some("owner"),
        )
        .map_err(|e| anyhow!("adopt mock Overleaf project: {e}"))?;

        self.with_window(cx, |shell, window, cx| {
            crate::overleaf::session_changed(cx);
            let bridge = shell.read(cx).overleaf.clone();
            bridge.update(cx, |bridge, cx| bridge.reload_link(cx));
            shell.update(cx, |shell, cx| {
                shell.open_path(main_path.clone(), Some(23), window, cx);
            });
        })?;

        let live = self
            .wait_for(cx, Duration::from_secs(30), |shell, cx| {
                let bridge = shell.read(cx).overleaf.read(cx);
                bridge.channel() == ChannelStatus::Live && bridge.live_file() == Some("main.tex")
            })
            .await;
        if !live {
            bail!("Overleaf mock live channel did not connect");
        }

        // Live mode's first automatic sync can run before the channel has
        // handed over the root folder uploads need, and fails with "still
        // preparing file uploads"; its error toast would sit in the shot.
        // Sync until one succeeds, which replaces that toast with the
        // success one, and let any sync still running finish.
        let mut synced = false;
        for _ in 0..10 {
            let outcome = self.with_window(cx, |shell, _, cx| {
                let bridge = shell.read(cx).overleaf.clone();
                bridge.update(cx, |bridge, cx| bridge.sync_reporting(cx))
            })?;
            if matches!(outcome.await, Ok(Ok(()))) {
                synced = true;
                break;
            }
            sleep(cx, Duration::from_millis(500)).await;
        }
        if !synced {
            bail!("Overleaf mock sync did not settle");
        }
        let idle = self
            .wait_for(cx, Duration::from_secs(15), |shell, cx| {
                !shell.read(cx).overleaf.read(cx).syncing()
            })
            .await;
        if !idle {
            bail!("Overleaf sync did not finish");
        }

        let q1 = "Attention turns a collection of token representations into context-sensitive representations";
        if let Some(pos) = utf16_offset(&main_text, q1) {
            mock.peer_commented(
                "main.tex",
                pos,
                q1,
                "This opening is abstract. Could we lead with what the reader will be able to do?",
            );
        }
        let q2 = "creating a path whose length grows with token distance";
        if let Some(pos) = utf16_offset(&main_text, q2) {
            mock.peer_commented(
                "main.tex",
                pos,
                q2,
                "Needs a citation here — Hochreiter 1991 or Bengio 1994.",
            );
        }
        let q3 = "producing quadratic time and memory growth in sequence length";
        if let Some(pos) = utf16_offset(&main_text, q3) {
            mock.peer_commented(
                "main.tex",
                pos,
                q3,
                "Worth giving a concrete number here? Memory at 32k tokens, say.",
            );
        }
        if let Some(pos) = utf16_offset(&main_text, "deliberately ") {
            mock.peer_suggested("main.tex", vec![insert(pos as usize, "carefully ")]);
        }
        mock.peer_chats("I left a few notes on the abstract and Section 1.");
        mock.peer_at("main.tex", 21, 0);

        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_overleaf_collab(Some(CollabTab::Comments), window, cx);
            });
        })?;

        let arrived = self
            .wait_for(cx, Duration::from_secs(15), |shell, cx| {
                let bridge = shell.read(cx).overleaf.read(cx);
                bridge.comments_in("main.tex").len() >= 3 && !bridge.peers().is_empty()
            })
            .await;
        if !arrived {
            bail!("Overleaf mock comments or remote cursor did not arrive");
        }

        let _ = self.open(cx, &main_path, Some(23))?;
        self.with_window(cx, |_, window, cx| window.blur(cx))?;
        Ok(mock)
    }

    async fn readme_formats(&self, cx: &mut AsyncApp) -> Result<()> {
        let root = self.root(cx).await?;
        let board = self.open(cx, &root.join("attention-map.excalidraw"), None)?;
        let board_drawn = self
            .wait_for(cx, Duration::from_secs(30), |_, cx| {
                board
                    .read(cx)
                    .structured()
                    .is_some_and(|doc| doc.read(cx).is_drawn())
            })
            .await;
        if !board_drawn {
            log::warn!("attention-map.excalidraw did not report structured drawn (native board?)");
        }

        let from = self.with_window(cx, |shell, _, cx| shell.read(cx).beside_from(cx))?;
        let notes = self.open(cx, &root.join("notes.md"), None)?;
        self.with_window(cx, {
            let notes = notes.clone();
            move |shell, window, cx| {
                notes.update(cx, |panel, cx| {
                    panel.set_document_view(DocumentView::Preview, window, cx)
                });
                shell.update(cx, |shell, cx| {
                    if let Some((from, shown)) = from
                        && let Some(view) = shell.view_of_document("notes.md", cx)
                    {
                        shell.place_beside(&view, &from, shown, cx);
                        shell.sync_views(window, cx);
                    }
                });
                window.blur(cx);
            }
        })?;
        let notes_drawn = self
            .wait_for(cx, Duration::from_secs(30), |_, cx| {
                notes
                    .read(cx)
                    .markdown_document()
                    .is_some_and(|doc| doc.read(cx).is_drawn())
            })
            .await;
        if !notes_drawn {
            bail!("notes.md Preview did not finish drawing");
        }
        Ok(())
    }

    async fn readme_history(&self, cx: &mut AsyncApp) -> Result<()> {
        self.with_window(cx, |shell, window, cx| {
            shell.update(cx, |shell, cx| shell.open_history(window, cx));
        })?;
        let loaded = self
            .wait_for(cx, Duration::from_secs(15), |shell, cx| {
                shell.read(cx).history.read(cx).versions_shown() >= 3
            })
            .await;
        if !loaded {
            bail!("History panel did not load versions");
        }
        self.with_window(cx, |shell, _, cx| {
            let history = shell.read(cx).history.clone();
            history.update(cx, |history, cx| {
                history.focus_entry("readme-agent-1", cx);
            });
        })?;
        let expanded = self
            .wait_for(cx, Duration::from_secs(15), |shell, cx| {
                shell.read(cx).history.read(cx).expanded_row().is_some()
            })
            .await;
        if !expanded {
            bail!("History panel did not expand readme-agent-1");
        }
        self.with_window(cx, |_, window, cx| window.blur(cx))?;
        Ok(())
    }
}
