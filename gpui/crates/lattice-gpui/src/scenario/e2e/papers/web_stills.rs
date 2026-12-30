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
<div id="figure" style="width:400px;height:700px"></div>
<div style="height:1200px"></div>
<script>
const local = "127.0.0.1:PORT";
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
            '<svg width="400" height="700" style="display:block"><rect width="200" height="200" fill="#1b4332"/>' +
            '<rect y="500" width="200" height="200" fill="#1b4332"/></svg>';
    }), 1500);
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
        for _ in 0..2 {
            let page = Page::Html {
                html: &html,
                // Plain http, so that only the app's rules stand between the
                // page and this computer.
                base: "http://example.com/post",
            };
            let captured = capture(page, &[(0, FigureAt::Id("figure".into()))], cx).await?;
            let picture = captured
                .pictures
                .first()
                .and_then(|(_, png)| image::load_from_memory(png).ok())
                .map(|image| image.into_rgba8());
            // Drawn by the script, not under the page's fixed header, and whole
            // though the page's scroll padding holds it low in the view. Near
            // the rectangles' green: the picture keeps the screen's color space.
            drawn.push(picture.as_ref().is_some_and(|image| {
                [(20, 20), (20, image.height().saturating_sub(20))]
                    .into_iter()
                    .all(|(x, y)| {
                        let [r, g, b, _] = image.get_pixel(x, y).0;
                        r < 80 && g > 40 && g < 110 && b < 90 && g > r
                    })
                    && image.height() * 4 == image.width() * 7
            }));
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
            drawn == [true, true] && !reached && refused_other_app,
            json!({
                "drawn": drawn,
                "reached": reached,
                "refused": refused,
                "sizes": sizes,
            }),
        );
        Ok(())
    }
}
