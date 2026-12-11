//! Settings › Overleaf › Git sync (the Tauri app's Git sync group in
//! `overleaf-connect.tsx`): whether the open project's files travel through
//! Overleaf's own sync or its git bridge, and the git token the bridge signs
//! in with.
//!
//! The token goes to the system keychain through lattice-core
//! (`overleaf_git_token`) and is never read back: the page learns only
//! whether one is saved. The switch goes through the window's bridge, which
//! leaves the live channel for git or joins it again for Overleaf's sync.

use gpui::{
    AnyElement, AppContext as _, Context, Entity, ParentElement as _, Styled as _, Subscription,
    Task, WeakEntity, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_kit::component::input::{InputEvent, InputState};
use lattice_core::overleaf::{OverleafLink, SyncVia};
use lattice_core::overleaf_git_token;
use lattice_i18n::t;
use lattice_ui::{
    ActiveLattice as _,
    components::{Button, Field, ToastLevel},
};

use super::{
    controls::{self, Marks, PageWidth, Row},
    overleaf_pane::OverleafConnection,
};
use crate::notices::{self, Notice};

/// The notice that asks for a token after a switch to git without one.
const TOKEN_MISSING_KEY: &str = "overleaf-git-token-missing";

/// The group's token form and what the keychain last said.
pub struct OverleafGit {
    /// Whether a token is saved; `None` until the keychain answers.
    saved: Option<bool>,
    draft: Entity<InputState>,
    busy: bool,
    _task: Option<Task<()>>,
    _switch: Option<Task<()>>,
    _subscription: Subscription,
}

impl OverleafGit {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let draft = cx.new(|cx| InputState::new(window, cx).masked(true));
        // Save follows what is typed.
        let subscription = cx.subscribe(&draft, |_, _, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        });
        let read = cx.background_spawn(async { overleaf_git_token::status() });
        let task = cx.spawn(async move |this, cx| {
            let status = read.await;
            this.update(cx, |this, cx| {
                // A keychain that cannot be read reads as no token: the
                // form still offers to save one.
                this.saved = Some(status.is_ok_and(|status| status.saved));
                cx.notify();
            })
            .ok();
        });
        Self {
            saved: None,
            draft,
            busy: false,
            _task: Some(task),
            _switch: None,
            _subscription: subscription,
        }
    }

    /// Keep `token` in the system keychain, or forget the saved one when it
    /// is `None`.
    fn save(&mut self, token: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        let run = cx.background_spawn(async move { overleaf_git_token::set(token) });
        let handle = window.window_handle();
        self._task = Some(cx.spawn(async move |this, cx| {
            let result = run.await;
            cx.update_window(handle, |_, window, cx| {
                this.update(cx, |this, cx| {
                    this.busy = false;
                    match result {
                        Ok(status) => {
                            this.saved = Some(status.saved);
                            this.draft
                                .update(cx, |input, cx| input.set_value("", window, cx));
                            notices::dismiss(TOKEN_MISSING_KEY, cx);
                        }
                        // The keychain's and the check's words name the
                        // problem, never the token.
                        Err(error) => {
                            notices::error(t!("Could not save the Overleaf git token"), error, cx)
                        }
                    }
                    cx.notify();
                })
                .ok();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Switch the open project between Overleaf's sync and the git bridge,
    /// then read the link back for the page.
    fn switch(
        &mut self,
        via: SyncVia,
        shell: &WeakEntity<crate::shell::Shell>,
        connection: Entity<OverleafConnection>,
        cx: &mut Context<Self>,
    ) {
        let Some(shell) = shell.upgrade() else {
            return;
        };
        let bridge = shell.read(cx).overleaf.clone();
        let answer = bridge.update(cx, |bridge, cx| bridge.set_sync_via(via, cx));
        let token_missing = self.saved == Some(false);
        self._switch = Some(cx.spawn(async move |_, cx| {
            let Ok(result) = answer.await else {
                return;
            };
            cx.update(|cx| match result {
                Ok(()) => {
                    connection.update(cx, |connection, cx| connection.load(cx));
                    if via == SyncVia::Git && token_missing {
                        notices::show(
                            Notice::new(ToastLevel::Info, t!("Add your Overleaf git token"))
                                .detail(t!("Git sync needs it below before it can sync"))
                                .key(TOKEN_MISSING_KEY),
                            cx,
                        );
                    }
                }
                Err(error) => {
                    notices::error(t!("Could not change how this project syncs"), error, cx)
                }
            });
        }));
    }

    /// The group: how the linked project syncs, when one is open, and the
    /// token.
    pub(super) fn render_group(
        &mut self,
        link: Option<&OverleafLink>,
        connection: &Entity<OverleafConnection>,
        shell: WeakEntity<crate::shell::Shell>,
        width: PageWidth,
        marks: &Marks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.palette().clone();
        let this = cx.entity();
        let mut rows = Vec::new();
        if let Some(link) = link {
            let via = link.sync_via;
            let select = {
                let this = this.clone();
                let connection = connection.clone();
                controls::select(
                    "overleaf-sync-via",
                    vec![
                        (SyncVia::Rest, t!("Overleaf sync").into()),
                        (SyncVia::Git, t!("Git bridge").into()),
                    ],
                    via,
                    move |via, _, cx| {
                        this.update(cx, |git, cx| {
                            git.switch(via, &shell, connection.clone(), cx)
                        })
                    },
                )
            };
            let described = match via {
                SyncVia::Git => t!(
                    "Live editing, chat and comments are off. You commit your own changes; Sync fetches, merges and pushes them"
                ),
                SyncVia::Rest => t!(
                    "Overleaf’s own sync. Choose Git bridge to sync the project’s repository through Overleaf’s git bridge instead"
                ),
            };
            rows.push(
                marks.row(
                    Row::new("overleaf-sync-via", t!("Sync files with"))
                        .description(described, cx)
                        .control(select),
                    width,
                    cx,
                ),
            );
        }
        let saved = self.saved;
        let disabled = self.busy || saved.is_none();
        let draft_empty = self.draft.read(cx).value().trim().is_empty();
        self.draft
            .update(cx, |input, cx| input.set_disabled(disabled, cx));
        super::localized::sync_placeholder(
            &self.draft,
            if saved == Some(true) {
                t!("Enter a replacement token")
            } else {
                t!("Paste your Overleaf git token")
            },
            window,
            cx,
        );
        let save = {
            let this = this.clone();
            Button::new("overleaf-git-token-save", t!("Save"))
                .compact()
                .disabled(disabled || draft_empty)
                .on_click(move |_, window, cx| {
                    this.update(cx, |git, cx| {
                        let token = git.draft.read(cx).value().trim().to_string();
                        git.save(Some(token), window, cx)
                    })
                })
        };
        let remove = (saved == Some(true)).then(|| {
            Button::new("overleaf-git-token-remove", t!("Remove token"))
                .compact()
                .ghost()
                .disabled(disabled)
                .on_click(move |_, window, cx| {
                    this.update(cx, |git, cx| git.save(None, window, cx))
                })
        });
        let described = match saved {
            None => t!("Checking the keychain…"),
            Some(true) => t!("Saved in the system keychain"),
            Some(false) => t!(
                "Create one in Overleaf under Account Settings → Git integration. Git access needs a plan that includes it"
            ),
        };
        let form = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(Field::new(&self.draft).disabled(disabled))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(4.))
                    .child(save)
                    .children(remove)
                    .when(self.busy, |row| {
                        row.child(crate::build::chip_mark::infinity_loader(
                            "overleaf-git-token-working",
                            px(14.),
                            &palette,
                        ))
                    }),
            );
        rows.push(controls::joined(
            marks.row(
                Row::new("overleaf-git-token", t!("Git token")).description(described, cx),
                width,
                cx,
            ),
            form,
        ));
        controls::group(Some(t!("Git sync").into()), rows, cx)
    }
}
