//! Photographing a webpage's script-drawn figures (`crate::web_stills`): the
//! page's scripts run, so it is given nothing of the app, reaches nothing on
//! this computer and opens no other app. The page here is hostile: it calls a
//! local server, tries an address of another app's, and draws its figure in an
//! animation frame only when it finds no message handler, no cookie left by an
//! earlier visit and no peer connections.
//!
//! Three more figures are built as huggingface.co/spaces/trl-lib/how-we-built-asyncgrpotrainer
//! and thinkingmachines.ai/blog/taming-reward-seeking build theirs: one drawn
//! in boxes inside a lazy frame left short; one whose lower chart draws only
//! once scrolled well into view, under a row set wider than the figure; and one
//! that settles and then animates over and over, as some on the first page do.
//! One of its parts repeats its id, as huggingface.co's smol-training-playbook
//! does, and two other elements share an id that therefore names neither.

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
<div id="framed" style="width:300px">
<iframe loading="lazy" style="display:block;width:100%;height:80px;border:0"
 srcdoc="<body style='margin:0'><div id='chart'></div><script>setTimeout(() => { chart.innerHTML =
 '<div style=&quot;height:100px;margin-right:50px;background:#1b4332&quot;></div>'.repeat(3); }, 500);</script>"></iframe>
</div>
<div style="height:1200px"></div>
<div id="low" style="width:300px;margin-left:200px">
<svg width="300" height="100" style="display:block"><rect width="300" height="100" fill="#1b4332"/></svg>
<div style="display:flex;justify-content:space-between;width:420px;margin-left:-60px;line-height:20px">
<span>TML-Honeypot</span><span>CheatBench</span></div>
<div style="height:1200px"></div>
<div id="reveal" style="height:200px"></div>
</div>
<div style="height:1200px"></div>
<div id="moving" style="width:200px">
<svg id="moving" width="200" height="200" style="display:block"><rect width="200" height="200" fill="#1b4332"/></svg>
</div>
<div style="height:1200px"></div>
<div id="twin" style="width:200px">
<svg width="200" height="200" style="display:block"><rect width="200" height="200" fill="#9b2226"/><rect width="100" height="100" fill="black"/></svg>
</div>
<div style="height:1200px"></div>
<div id="twin" style="width:200px">
<svg width="200" height="200" style="display:block"><rect width="200" height="200" fill="#1b4332"/><rect width="100" height="100" fill="black"/></svg>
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
// Never the same twice for 3 s, save for a short rest, then animating for good.
const moving = document.getElementById("moving");
seen(moving, () => {
    const rect = moving.querySelector("rect");
    let width = 0;
    const drawing = setInterval(() => rect.setAttribute("width", 40 + (width++ % 100)), 50);
    setTimeout(() => {
        clearInterval(drawing);
        rect.setAttribute("width", 200);
        setTimeout(() => setInterval(
            () => rect.animate([{ opacity: 1 }, { opacity: 0.9 }], 400), 200), 600);
    }, 3000);
});
// As a chart that reveals itself does, leaving out the view's lower edge.
const reveal = document.getElementById("reveal");
new IntersectionObserver((entries, observer) => {
    if (!entries[0].isIntersecting) return;
    observer.disconnect();
    reveal.style.background = "#1b4332";
}, { rootMargin: "0px 0px -18% 0px" }).observe(reveal);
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
        let mut framed = Vec::new();
        let mut revealed = Vec::new();
        let mut settled = Vec::new();
        let mut unnamed = Vec::new();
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
                (4, FigureAt::Id("framed".into())),
                (5, FigureAt::Id("low".into())),
                (6, FigureAt::Id("moving".into())),
                (7, FigureAt::Id("twin".into())),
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
            let numbered = |wanted: usize| {
                captured
                    .pictures
                    .iter()
                    .find(|(number, _)| *number == wanted)
                    .and_then(|(_, png)| image::load_from_memory(png).ok())
                    .map(|image| image.into_rgba8())
            };
            let green = |[r, g, b, _]: [u8; 4]| r < 80 && g > 40 && g < 110 && b < 90 && g > r;
            // All three boxes, past the height the frame was left at.
            framed.push(numbered(4).is_some_and(|image| {
                image.height() == image.width() && green(image.get_pixel(20, image.height() - 20).0)
            }));
            // Its lower chart drawn, and the wider row whole.
            revealed.push(numbered(5).is_some_and(|image| {
                // 420 CSS pixels at two each, where the figure's box is 300.
                image.width() == 840
                    && green(image.get_pixel(image.width() / 2, image.height() - 20).0)
            }));
            // Kept, though it is animating when its time runs out.
            settled.push(numbered(6).is_some_and(|image| green(image.get_pixel(20, 20).0)));
            unnamed.push(captured.pictures.iter().all(|(number, _)| *number != 7));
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
                && framed == [true, true]
                && revealed == [true, true]
                && settled == [true, true]
                && unnamed == [true, true]
                && !reached
                && refused_other_app,
            json!({
                "drawn": drawn,
                "kept": kept,
                "loaded": loaded,
                "unfinished": unfinished,
                "framed": framed,
                "revealed": revealed,
                "settled": settled,
                "unnamed": unnamed,
                "reached": reached,
                "refused": refused,
                "sizes": sizes,
            }),
        );
        Ok(())
    }
}
