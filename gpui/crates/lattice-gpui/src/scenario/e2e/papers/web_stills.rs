//! Photographing a webpage's script-drawn figures (`crate::web_stills`): the
//! page's scripts run, so it is given nothing of the app, reaches nothing on
//! this computer and opens no other app. The page here is hostile: it calls a
//! local server, tries an address of another app's, and draws its figure in an
//! animation frame only when it finds no message handler, no cookie left by an
//! earlier visit and no peer connections.

use std::{io::ErrorKind, net::TcpListener};

use anyhow::Result;
use gpui::AsyncApp;
use lattice_core::papers::FigureAt;
use serde_json::json;

use super::super::Steps;
use crate::{
    scenario::Run,
    web_stills::{Page, capture},
};

const PAGE: &str = r##"<!doctype html><body>
<header style="position:fixed;top:0;left:0;width:100%;height:300px;background:red"></header>
<div style="height:1200px"></div>
<style>html { scroll-padding-top: 300px; }</style>
<div id="figure" style="width:400px;height:700px;overflow-x:auto" aria-busy="true"></div>
<div style="height:1200px"></div>
<div id="later" style="width:200px">
<div style="position:sticky;top:0"><svg width="200" height="200" style="display:block"><rect width="200" height="200" fill="#1b4332"/></svg></div>
<div style="height:100px;background:black"></div>
</div>
<div style="height:1200px"></div>
<div id="loader" style="width:200px">
<svg width="200" height="200" style="display:block"><rect width="200" height="200" fill="black"/></svg>
<p>Loading the world</p>
</div>
<div style="height:1200px"></div>
<div id="early" style="width:200px">
<svg width="200" height="200" style="display:block"><rect width="200" height="200" fill="black"/><rect width="100" height="100" fill="#1b4332"/></svg>
</div>
<div style="height:1200px"></div>
<script>
const local = "127.0.0.1:PORT";
// Calls `then` once, when the element is first looked at.
function seen(element, then) {
    new IntersectionObserver((entries, observer) => {
        if (!entries[0].isIntersecting) return;
        observer.disconnect();
        then();
    }).observe(element);
}
// A loading screen of the page's own, standing still for 3 s, then faded out
// over a figure that goes on drawing, never still, until 9 s: past the time of
// one figure counted from the start.
const loader = document.getElementById("loader");
seen(loader, () => setTimeout(() => {
    loader.querySelector("p").style.opacity = "0";
    const rect = loader.querySelector("rect");
    let width = 0;
    const drawing = setInterval(() => rect.setAttribute("width", 40 + (width++ % 100)), 50);
    setTimeout(() => {
        clearInterval(drawing);
        rect.setAttribute("width", 200);
        rect.setAttribute("fill", "#1b4332");
    }, 6000);
}, 3000));
// One that says it is loading only after it was first looked at, and never
// finishes.
const early = document.getElementById("early");
seen(early, () => setTimeout(() => early.insertAdjacentHTML("beforeend", "<p>Loading</p>"), 100));
fetch("http://" + local + "/fetch", { mode: "no-cors" }).catch(() => {});
new Image().src = "http://localhost:PORT/image";
new WebSocket("ws://" + local + "/socket");
const handlers = window.webkit && window.webkit.messageHandlers;
const before = document.cookie;
document.cookie = "visited=1; max-age=60";
location.href = "lattice-e2e-other-app:open";
if (!handlers && before === "" && !window.RTCPeerConnection) {
    setTimeout(() => requestAnimationFrame(() => {
        document.getElementById("figure").innerHTML =
            '<svg width="600" height="700" style="display:block"><rect width="200" height="200" fill="#1b4332"/>' +
            '<rect y="500" width="200" height="200" fill="#1b4332"/></svg>';
    }), 1500);
    // The rest arrives later, the figure saying it is busy until then.
    setTimeout(() => {
        const figure = document.getElementById("figure");
        figure.querySelector("svg").insertAdjacentHTML("beforeend",
            '<rect x="400" width="200" height="200" fill="#1b4332"/>');
        figure.removeAttribute("aria-busy");
    }, 3000);
}
</script>
</body>"##;

impl Run {
    pub(super) async fn papers_web_stills(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
    ) -> Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let html = PAGE.replace("PORT", &listener.local_addr()?.port().to_string());
        // Twice, so that a cookie kept from the first visit would show.
        let mut drawn = Vec::new();
        let mut refused = Vec::new();
        let mut sizes = Vec::new();
        let mut kept = Vec::new();
        let mut loaded = Vec::new();
        let mut unfinished = Vec::new();
        for _ in 0..2 {
            let page = Page::Html {
                html: &html,
                // Plain http, so that only the app's rules stand between the
                // page and this computer.
                base: "http://example.com/post",
            };
            let figures = [
                (0, FigureAt::Id("figure".into())),
                (1, FigureAt::Id("later".into())),
                (2, FigureAt::Id("loader".into())),
                (3, FigureAt::Id("early".into())),
            ];
            let captured = capture(page, &figures, cx).await?;
            let picture = captured
                .pictures
                .first()
                .and_then(|(_, png)| image::load_from_memory(png).ok())
                .map(|image| image.into_rgba8());
            // Drawn by the script, not under the page's fixed header, and whole:
            // low in the view by the page's scroll padding, wider than the box
            // that scrolls it, and finished only after it stops being busy. Near
            // the rectangles' green: the picture keeps the screen's color space.
            drawn.push(picture.as_ref().is_some_and(|image| {
                [
                    (20, 20),
                    (20, image.height().saturating_sub(20)),
                    (image.width().saturating_sub(20), 20),
                ]
                .into_iter()
                .all(|(x, y)| {
                    let [r, g, b, _] = image.get_pixel(x, y).0;
                    r < 80 && g > 40 && g < 110 && b < 90 && g > r
                }) && image.height() * 6 == image.width() * 7
            }));
            // Its own sticky part is still there after the first figure's turn.
            let later = captured
                .pictures
                .get(1)
                .and_then(|(_, png)| image::load_from_memory(png).ok())
                .map(|image| image.into_rgba8().get_pixel(20, 20).0);
            kept.push(
                later.is_some_and(|[r, g, b, _]| r < 80 && g > 40 && g < 110 && b < 90 && g > r),
            );
            // Not its loading screen, nor halfway through drawing.
            let loader = captured
                .pictures
                .iter()
                .find(|(number, _)| *number == 2)
                .and_then(|(_, png)| image::load_from_memory(png).ok())
                .map(|image| image.into_rgba8().get_pixel(20, 20).0);
            loaded.push(
                loader.is_some_and(|[r, g, b, _]| r < 80 && g > 40 && g < 110 && b < 90 && g > r),
            );
            // Not the picture taken before it said it was loading.
            unfinished.push(captured.pictures.iter().all(|(number, _)| *number != 3));
            sizes.push(picture.map(|image| image.dimensions()));
            refused.push(captured.refused);
        }
        let reached = !matches!(
            listener.accept(),
            Err(error) if error.kind() == ErrorKind::WouldBlock
        );
        let refused_other_app = refused
            .iter()
            .all(|schemes| schemes.iter().any(|s| s == "lattice-e2e-other-app"));
        steps.check(
            "a webpage's script-drawn figure is photographed by a page that reaches nothing here",
            drawn == [true, true]
                && kept == [true, true]
                && loaded == [true, true]
                && unfinished == [true, true]
                && !reached
                && refused_other_app,
            json!({
                "drawn": drawn,
                "kept": kept,
                "loaded": loaded,
                "unfinished": unfinished,
                "reached": reached,
                "refused": refused,
                "sizes": sizes,
            }),
        );
        Ok(())
    }
}
