//! The connected programs as the title bar lists them: what each is called,
//! where it came from and since when, and the sweep that drops the ones no
//! longer there.

use std::{net::IpAddr, sync::Arc};

use gpui::{App, AppContext as _, Task};

use crate::app_log::Level;
use crate::mcp::{
    peer_name,
    server::{self, Caller, ClientId, liveness},
};

use super::{label_of, log, notify_shells, service, service_mut};

/// Where a client's connection came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// An older bridge, or a program on the socket itself, which does not say.
    Unknown,
    ThisComputer,
    /// Over SSH, with the computer's name where one is known.
    Ssh(IpAddr, Option<String>),
}

/// A client connected now, as the title bar lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Client {
    pub id: ClientId,
    /// What it called itself in `initialize`; empty until it has.
    pub name: String,
    pub source: Source,
    /// Milliseconds since the Unix epoch.
    pub connected_at: i64,
}

impl Client {
    /// The name the title bar and the log use.
    pub fn label(&self) -> String {
        if self.name.is_empty() {
            "MCP client".to_string()
        } else {
            self.name.clone()
        }
    }

    pub(super) fn joined(id: ClientId, caller: Option<Caller>) -> Self {
        let source = match caller {
            Some(Caller {
                from: Some(address),
                ..
            }) => Source::Ssh(address, None),
            Some(Caller { pings: true, .. }) => Source::ThisComputer,
            _ => Source::Unknown,
        };
        Self {
            id,
            name: String::new(),
            source,
            connected_at: chrono::Utc::now().timestamp_millis(),
        }
    }
}

/// Ask for the name of the computer client `id` came from, off the main
/// thread, and put it in the list when it is known.
pub(super) fn name_machine(id: ClientId, cx: &mut App) {
    let address = service(cx)
        .clients
        .iter()
        .find_map(|client| match client.source {
            Source::Ssh(address, _) if client.id == id => Some(address),
            _ => None,
        });
    let Some(address) = address else {
        return;
    };
    let found = cx
        .background_executor()
        .spawn(async move { peer_name::machine_name(address) });
    cx.spawn(async move |cx| {
        let Some(name) = found.await else {
            return;
        };
        cx.update(|cx| {
            let clients = &mut service_mut(cx).clients;
            // The host may have restarted, which numbers clients afresh.
            if let Some(client) = clients
                .iter_mut()
                .find(|client| client.id == id && client.source == Source::Ssh(address, None))
            {
                client.source = Source::Ssh(address, Some(name));
                notify_shells(cx);
            }
        });
    })
    .detach();
}

/// Sweep the connections every [`liveness::PING_EVERY`] while the task is
/// kept, logging each one dropped.
pub(super) fn sweep_while_running(stopper: Arc<server::Stopper>, cx: &mut App) -> Task<()> {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(liveness::PING_EVERY).await;
            // A ping is a write that can wait on the program's pipe.
            let sweeper = stopper.clone();
            let dropped = cx.background_spawn(async move { sweeper.sweep() }).await;
            cx.update(|cx| {
                for id in dropped {
                    let who = label_of(id, cx);
                    log(cx, Level::Info, "MCP client stopped answering", &who);
                }
            });
        }
    })
}
