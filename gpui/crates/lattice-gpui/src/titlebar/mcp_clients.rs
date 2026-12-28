//! The programs connected to Lattice's MCP host, in the title bar.
//!
//! Shown only while at least one is connected: it is how the writer sees that
//! an outside agent is reading and writing the project, and how they cut one
//! off without turning the host off.

use gpui::{AnyElement, Context};

use lattice_i18n::{Locale, t};

use crate::{
    history::time,
    shell::{
        Shell,
        mcp_host::{Client, Source},
    },
};

/// The line under a client's row: where it came from and since when, which
/// tells two connections of one program apart.
fn whence(client: &Client, locale: Locale) -> String {
    let day = time::day_name(client.connected_at, locale);
    let time = time::clock_time(client.connected_at, locale);
    let source = match &client.source {
        Source::Unknown => {
            return t!("connected {day}, {time}", day = day, time = time).to_string();
        }
        Source::ThisComputer => t!("This computer").to_string(),
        Source::Ssh(address, name) => {
            let host = name.clone().unwrap_or_else(|| address.to_string());
            t!("SSH from {host}", host = host).to_string()
        }
    };
    t!(
        "{source} · connected {day}, {time}",
        source = source,
        day = day,
        time = time
    )
    .to_string()
}

/// The indicator, with a Disconnect item per client; `None` with no client.
pub(super) fn mcp_clients(cx: &mut Context<Shell>) -> Option<AnyElement> {
    use gpui::{IntoElement as _, ParentElement as _, Styled as _, div, px};
    use lattice_ui::{
        Icon,
        components::{IconButton, MenuAction, MenuPopover, Surface},
        parity,
    };

    let clients = crate::shell::mcp_host::clients(cx);
    if clients.is_empty() {
        return None;
    }
    let tooltip = match clients.as_slice() {
        [only] => only.label(),
        many => t!("{count} programs connected", count = many.len()).to_string(),
    };
    let menu = MenuPopover::new(
        "mcp-clients-menu",
        IconButton::new("mcp-clients", Icon::PLUGS)
            .surface(Surface::Titlebar)
            .tooltip(tooltip),
        move |menu, _, _| {
            clients
                .iter()
                .fold(
                    menu.min_w(px(200.))
                        .label(t!("Programs connected to Lattice")),
                    |menu, client| {
                        let id = client.id;
                        let detail = whence(client, lattice_i18n::locale());
                        menu.item(
                            MenuAction::new(
                                t!("Disconnect {name}", name = client.label()),
                                move |_, cx| crate::shell::mcp_host::disconnect(id, cx),
                            )
                            .icon(Icon::PLUGS)
                            .detail(detail),
                        )
                    },
                )
                .separator()
                .item(MenuAction::dispatch(
                    t!("Connect another agent…"),
                    Box::new(crate::shell::commands::ConnectAgent),
                ))
        },
    );
    // The scenario finds the button by this region, to press it.
    Some(
        div()
            .relative()
            .child(menu)
            .children(parity::probe("titlebar/mcp-clients"))
            .into_any_element(),
    )
}
