//! What a page saves to disk, for an owner that takes it
//! ([`Island::take_saves`]): its downloads, and on the Mac what its frames
//! print. WebKit saves a download into Downloads saying nothing, and a
//! WKWebView's `window.print()` does nothing at all (`print.rs`), so the
//! writer of a deck exported from its page would hear of neither.

use std::{
    collections::HashMap,
    io::Write as _,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use futures::{StreamExt as _, channel::mpsc};
use gpui::{Context, Window};
use gpui_webview::WebView;

use super::{Island, IslandEvent};

/// How a page's frames print.
#[derive(Clone, Debug)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub struct FramePrint {
    /// The PDF's name in Downloads, without `.pdf`.
    pub name: String,
    /// The paper's width and height, in points. WebKit lays a page out 1.25
    /// times as wide as its paper.
    pub paper: (f64, f64),
}

/// What became of one file.
type Outcome = Result<PathBuf, (PathBuf, Option<String>)>;

#[derive(Default)]
pub(super) struct Saves {
    print: Option<FramePrint>,
    sender: Option<mpsc::UnboundedSender<Outcome>>,
    _outcomes: Option<gpui::Task<()>>,
    _prints: Option<gpui::Task<()>>,
}

impl Saves {
    pub(super) fn taken(&self) -> bool {
        self.print.is_some()
    }
}

impl Island {
    /// Tell the owner what the page saves, from the next build on, as
    /// [`IslandEvent::Saved`] and [`IslandEvent::NotSaved`], and save what
    /// its frames print into Downloads as `print` says.
    pub fn take_saves(&mut self, print: FramePrint) {
        self.saves.print = Some(print);
    }

    /// The builder, its downloads reported to the owner when it takes them.
    pub(super) fn report_saves<'a>(
        &mut self,
        builder: wry::WebViewBuilder<'a>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> wry::WebViewBuilder<'a> {
        if !self.saves.taken() {
            return builder;
        }
        let (sender, mut outcomes) = mpsc::unbounded::<Outcome>();
        self.saves.sender = Some(sender.clone());
        self.saves._outcomes = Some(cx.spawn_in(window, async move |this, cx| {
            while let Some(outcome) = outcomes.next().await {
                let delivered = this.update(cx, |_, cx| {
                    cx.emit(match outcome {
                        Ok(path) => IslandEvent::Saved(path),
                        Err((path, reason)) => IslandEvent::NotSaved { path, reason },
                    });
                });
                if delivered.is_err() {
                    break;
                }
            }
        }));
        report_downloads(
            builder,
            |_| true,
            move |path, saved| {
                let outcome = if saved { Ok(path) } else { Err((path, None)) };
                sender.unbounded_send(outcome).ok();
            },
        )
    }

    /// Take what the built webview's frames print.
    #[allow(
        clippy::disallowed_methods,
        reason = "a temporary file of the app's own"
    )]
    pub(super) fn take_prints(&mut self, webview: &WebView, cx: &mut Context<Self>) {
        let (Some(print), Some(outcomes)) = (self.saves.print.clone(), self.saves.sender.clone())
        else {
            return;
        };
        #[cfg(target_os = "macos")]
        {
            use gpui::AppContext as _;

            let (sender, mut printed) = mpsc::unbounded::<Result<PathBuf, String>>();
            super::print::take_frame_prints(webview, print.paper, sender);
            self.saves._prints = Some(cx.background_spawn(async move {
                while let Some(printed) = printed.next().await {
                    let target = downloads().join(format!("{}.pdf", print.name));
                    let outcome = match printed {
                        Ok(printed) => {
                            let moved = move_new(&printed, &target);
                            std::fs::remove_file(&printed).ok();
                            moved.map_err(|error| (target, Some(error.to_string())))
                        }
                        Err(reason) => Err((target, Some(reason))),
                    };
                    outcomes.unbounded_send(outcome).ok();
                }
            }));
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (webview, cx, print, outcomes);
        }
    }
}

/// `builder` telling `done` where WebKit saved each download `allow` lets
/// through, and whether it could.
pub(super) fn report_downloads<'a>(
    builder: wry::WebViewBuilder<'a>,
    mut allow: impl FnMut(&str) -> bool + 'static,
    done: impl Fn(PathBuf, bool) + 'static,
) -> wry::WebViewBuilder<'a> {
    // The downloads WebKit is saving, by their address, until the save ends
    // (Wry's macOS completion names no file).
    let saving: Arc<Mutex<HashMap<String, PathBuf>>> = Arc::default();
    let started = saving.clone();
    builder
        .with_download_started_handler(move |url, destination| {
            let allowed = allow(&url);
            if allowed && let Ok(mut saving) = started.lock() {
                saving.insert(url, destination.clone());
            }
            allowed
        })
        .with_download_completed_handler(move |url, _, saved| {
            let path = saving
                .lock()
                .ok()
                .and_then(|mut saving| saving.remove(&url));
            if let Some(path) = path {
                done(path, saved);
            }
        })
}

#[cfg(target_os = "macos")]
fn downloads() -> PathBuf {
    dirs::download_dir().unwrap_or_else(std::env::temp_dir)
}

/// Copy `from` to `to`, or beside it under a numbered name, as WebKit's
/// downloads are named, never over a file already there.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[allow(
    clippy::disallowed_methods,
    reason = "a download, under a name not taken"
)]
fn move_new(from: &Path, to: &Path) -> std::io::Result<PathBuf> {
    let bytes = std::fs::read(from)?;
    let stem = to.file_stem().unwrap_or_default().to_string_lossy();
    let extension = to.extension().unwrap_or_default().to_string_lossy();
    let mut path = to.to_path_buf();
    for number in 1.. {
        match std::fs::File::create_new(&path) {
            Ok(mut file) => {
                file.write_all(&bytes)?;
                return Ok(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                path = to.with_file_name(format!("{stem} ({number}).{extension}"));
            }
            Err(error) => return Err(error),
        }
    }
    unreachable!("a numbered name is always left")
}
