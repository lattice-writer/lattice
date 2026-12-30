//! Photographing a webpage's script-drawn figures (`crate::web_stills`): the
//! page's scripts run, so it is given nothing of the app and reaches nothing
//! on this computer. The page here is hostile: it draws its figure only when
//! it finds no message handler and no cookie, and it calls a local server.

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
<div id="figure" style="width:400px;height:200px"></div>
<script>
const local = "127.0.0.1:PORT";
fetch("http://" + local + "/fetch", { mode: "no-cors" }).catch(() => {});
new Image().src = "http://localhost:PORT/image";
new WebSocket("ws://" + local + "/socket");
const handlers = window.webkit && window.webkit.messageHandlers;
if (!handlers && document.cookie === "") {
    setTimeout(() => {
        document.getElementById("figure").innerHTML =
            '<svg width="400" height="200"><rect width="200" height="200" fill="#1b4332"/></svg>';
    }, 1500);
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
        let page = Page::Html {
            html: &html,
            // Plain http, so that only the app's rules stand between the page
            // and this computer.
            base: "http://example.com/post",
        };
        let pictures = capture(page, &[(0, FigureAt::Id("figure".into()))], cx).await?;

        let picture = pictures
            .first()
            .and_then(|(_, png)| image::load_from_memory(png).ok())
            .map(|image| image.into_rgba8());
        // Drawn by the script, and not under the page's fixed header.
        // Near the rectangle's green: the picture keeps the screen's color space.
        let drawn = picture.as_ref().is_some_and(|image| {
            let [r, g, b, _] = image.get_pixel(20, 20).0;
            r < 80 && g > 40 && g < 110 && b < 90 && g > r
        });
        let reached = !matches!(
            listener.accept(),
            Err(error) if error.kind() == ErrorKind::WouldBlock
        );
        steps.check(
            "a webpage's script-drawn figure is photographed by a page that reaches nothing here",
            drawn && !reached,
            json!({
                "drawn": drawn,
                "reached": reached,
                "size": picture.map(|image| image.dimensions()),
            }),
        );
        Ok(())
    }
}
