//! The window's side of review with Overleaf: each open editor shows the
//! comments and suggestions on its file (`editor_panel::overleaf_review`),
//! refreshed whenever the bridge changes, and a suggestion card's Accept or
//! Reject goes to the bridge.

use std::path::PathBuf;

use gpui::{App, Context, Entity, SharedString, WeakEntity, Window};
use lattice_i18n::t;
use serde_json::{Value, json};

use super::Shell;
use crate::{
    editor_panel::{
        ChangeMark, CommentMark, EditorPanel, MarginMessage, MarginMode, OverleafReviewSummary,
        ReviewAction,
    },
    overleaf::{
        bridge::OverleafBridge,
        people::{people_hues, person_color},
    },
};

/// What a `.tex` file's Visual page runs the Tauri app's Overleaf comment
/// marks and margin review from: the file's threads where they are
/// anchored, everyone's hues as the Tauri app keys them, the window's
/// margin review mode and whether this account may act. The page lists the
/// file as its own document, so an anchor's document is the file's path.
fn visual_review(bridge: &OverleafBridge, path: &str, mode: MarginMode) -> Value {
    let (anchors, threads): (Vec<Value>, Vec<Value>) = bridge
        .comments_in(path)
        .into_iter()
        .map(|(range, thread)| {
            let anchor = json!({
                "threadId": range.thread_id,
                "docId": path,
                "position": range.position,
                "quote": range.quote,
            });
            (anchor, serde_json::to_value(thread).unwrap_or(Value::Null))
        })
        .unzip();
    let mode = match mode {
        MarginMode::Auto => "auto",
        MarginMode::Markers => "markers",
        MarginMode::Off => "off",
    };
    let changes = changes_payload(bridge, path);
    json!({
        "threads": threads,
        "anchors": anchors,
        "hues": people_hues(bridge, path),
        "mode": mode,
        "canAct": bridge.can_review(),
        "changes": changes["changes"],
        "authors": changes["authors"],
    })
}

/// A file's Overleaf suggestions, their authors' names and whether this
/// account may act on them, for a visual editor's marks, cards and margin
/// review (`overleafTrackChangesExtension`; `markdownVisualChanges`).
fn changes_payload(bridge: &OverleafBridge, path: &str) -> Value {
    let changes = bridge
        .live_review(path)
        .map(|review| review.changes.clone())
        .unwrap_or_default();
    let mut authors: Vec<(String, String)> = Vec::new();
    for user in changes
        .iter()
        .filter_map(|change| change.user_id.as_deref())
    {
        if !authors.iter().any(|(id, _)| id == user)
            && let Some(name) = bridge.author_name(Some(user))
        {
            authors.push((user.to_string(), name.to_string()));
        }
    }
    json!({ "changes": changes, "authors": authors, "canAct": bridge.can_review() })
}

fn check_auto_move_agent_ready(
    bridge: &Entity<OverleafBridge>,
    token: &(PathBuf, u64, String),
    cx: &mut App,
) -> bool {
    let sync_enabled = bridge.read(cx).sync_track_changes_enabled();
    if !sync_enabled {
        return true;
    }
    if bridge.read(cx).agent_hold_not_ready(cx) {
        if let Some(store) = crate::history::review_mode::store::try_store(cx) {
            store.update(cx, |st, cx| {
                st.retry_tracking_if_failed(&token.0, true, cx);
                st.ensure(&token.0, cx);
            });
        }
        crate::notices::info(
            t!("Overleaf Review"),
            t!("Waiting for Track changes to finish scanning local edits."),
            cx,
        );
        return false;
    }
    bridge.update(cx, |b, cx| b.prune_cleared_unpromoted(cx));
    if bridge.read(cx).has_pending_unpromoted_write() {
        crate::notices::error(
            t!("Overleaf Review"),
            t!("Saving Overleaf Review setting; try again in a moment."),
            cx,
        );
        return false;
    }
    let accepted_agent = crate::history::review_mode::store::try_store(cx)
        .map(|st| st.read(cx).locally_accepted_agent_paths(&token.0))
        .unwrap_or_default();
    let persisted_unpromoted: std::collections::BTreeSet<String> =
        bridge.read(cx).unpromoted_paths().into_iter().collect();
    let unpersisted_agent = accepted_agent
        .iter()
        .any(|path| token.0.join(path).is_file() && !persisted_unpromoted.contains(path));
    if unpersisted_agent {
        crate::notices::error(
            t!("Overleaf Review"),
            t!("Saving Overleaf Review setting; try again in a moment."),
            cx,
        );
        return false;
    }
    true
}

impl Shell {
    /// Every open editor shows its file's comments and suggestions.
    pub(super) fn show_overleaf_review(&mut self, cx: &mut Context<Self>) {
        self.overleaf
            .update(cx, |bridge, cx| bridge.prune_cleared_unpromoted(cx));
        let bridge = self.overleaf.read(cx);
        let can_act = bridge.can_review();
        let mode = self.margin_mode;
        let availability = bridge.track_changes_availability();
        let linked = bridge.linked();
        let enabled = bridge.sync_track_changes_enabled();
        let active_sync = bridge.sync_track_changes_active();
        let available = availability.is_available();
        let checking = bridge.checking_capability();
        let can_open_settings = availability.can_open_settings();
        let reason = availability.reason();
        let last_checked = bridge.last_capability_check().map(SharedString::from);
        let auto_move_agent_edits = bridge.auto_move_agent_edits_enabled(cx);
        let unpromoted_paths = bridge.unpromoted_paths();
        let remote_busy = bridge.review_busy().is_some();
        let remote_error = bridge.review_error().cloned();
        type Shown = (
            Entity<EditorPanel>,
            Vec<CommentMark>,
            Vec<ChangeMark>,
            OverleafReviewSummary,
            Option<Value>,
            Option<Value>,
        );
        let shown: Vec<Shown> = self
            .open_editors()
            .into_iter()
            .filter_map(|editor| {
                let path = editor.read(cx).relative().to_string();
                if bridge.typing_unsent(&path) {
                    return None;
                }
                let comments = bridge
                    .comments_in(&path)
                    .into_iter()
                    .map(|(range, thread)| {
                        let opener = thread.messages.first();
                        let color = opener.map_or(person_color(bridge, "", None, false), |m| {
                            person_color(bridge, &m.author_name, m.author_email.as_deref(), m.mine)
                        });
                        let messages = thread
                            .messages
                            .iter()
                            .map(|m| MarginMessage {
                                author: if m.mine {
                                    t!("You").into()
                                } else {
                                    m.author_name.clone().into()
                                },
                                color: person_color(
                                    bridge,
                                    &m.author_name,
                                    m.author_email.as_deref(),
                                    m.mine,
                                ),
                                at: chrono::DateTime::from_timestamp_millis(m.timestamp)
                                    .map(|at| {
                                        crate::overleaf::picker::relative_time(&at.to_rfc3339())
                                    })
                                    .unwrap_or_default(),
                                content: m.content.clone(),
                            })
                            .collect();
                        CommentMark {
                            messages,
                            len: range.quote.encode_utf16().count() as i64,
                            from: range.position,
                            thread_id: range.thread_id,
                            color,
                        }
                    })
                    .collect();
                let editor_text = editor.read(cx).review_text(cx);
                let changes: Vec<_> = bridge
                    .live_review(&path)
                    .map(|review| {
                        review
                            .changes
                            .iter()
                            .map(|change| ChangeMark {
                                author: bridge
                                    .author_name(change.user_id.as_deref())
                                    .map(|name| name.to_string().into())
                                    .unwrap_or_else(|| t!("Unknown").into()),
                                change: change.clone(),
                                can_act,
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let remote_changes_count = changes
                    .iter()
                    .filter(|mark| is_drawable_change(&editor_text, &mark.change))
                    .count();
                let summary = OverleafReviewSummary {
                    linked,
                    enabled,
                    active: active_sync && bridge.live_review(&path).is_some(),
                    project_sync_active: active_sync,
                    available,
                    checking,
                    can_open_settings,
                    reason: reason.clone(),
                    last_checked: last_checked.clone(),
                    auto_move_agent_edits,
                    unpromoted_file: unpromoted_paths.contains(&path),
                    unpromoted_paths: unpromoted_paths.clone(),
                    remote_changes_count,
                    can_accept_remote: can_act,
                    remote_busy,
                    remote_error: remote_error.clone(),
                };
                // Only a `.tex` file has a Visual page to send it to.
                let visual = editor
                    .read(cx)
                    .latex_view(cx)
                    .map(|_| visual_review(bridge, &path, mode));
                // A Markdown file's visual editor paints the suggestions too.
                let markdown = editor
                    .read(cx)
                    .paints_markdown_changes()
                    .then(|| changes_payload(bridge, &path));
                Some((editor, comments, changes, summary, visual, markdown))
            })
            .collect();
        let active = self
            .active_editor()
            .map(|editor| editor.read(cx).relative().to_string());
        self.overleaf_collab
            .update(cx, |panel, cx| panel.set_active(active, cx));
        for (editor, comments, changes, summary, visual, markdown) in shown {
            editor.update(cx, |editor, cx| {
                editor.set_margin_mode(mode, cx);
                editor.set_overleaf_review_summary(summary, cx);
                editor.set_overleaf_review(comments, changes, cx);
                if let Some(visual) = visual {
                    editor.set_overleaf_visual_review(visual, cx);
                }
                if let Some(markdown) = markdown {
                    editor.set_markdown_overleaf_changes(markdown, cx);
                }
            });
        }
    }

    /// A suggestion card's or a margin card's action.
    pub(super) fn overleaf_review_action(
        &mut self,
        editor: &Entity<EditorPanel>,
        action: &ReviewAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = editor.read(cx).relative().to_string();
        match action {
            ReviewAction::Accept(id) => self.overleaf.update(cx, |bridge, cx| {
                bridge.accept_changes(&path, vec![id.clone()], cx)
            }),
            ReviewAction::Reject(id) => self.overleaf.update(cx, |bridge, cx| {
                bridge.reject_changes(&path, vec![id.clone()], cx)
            }),
            ReviewAction::AcceptAll => {
                let Some(token) = self.overleaf.read(cx).project_token() else {
                    return;
                };
                let Some(doc_id) = self.overleaf.read(cx).doc_of_path(&path) else {
                    return;
                };
                let editor_text = editor.read(cx).review_text(cx);
                let snapshots: Vec<lattice_core::overleaf_rt::TrackedChange> = self
                    .overleaf
                    .read(cx)
                    .live_review(&path)
                    .map(|review| {
                        review
                            .changes
                            .iter()
                            .filter(|c| is_drawable_change(&editor_text, c))
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default();
                let count = snapshots.len();
                if count == 0 {
                    return;
                }
                let bridge = self.overleaf.clone();
                let accept_path = path.clone();
                crate::confirm::ask(
                    crate::confirm::Confirm::new(t!("Accept all {0} Overleaf suggestions?", count))
                        .body(t!("Accepting on Overleaf is permanent and cannot be undone with ⌘Z."))
                        .confirm_label(t!("Accept all"))
                        .on_confirm(move |_, cx| {
                            bridge.update(cx, |bridge, cx| {
                                if !bridge.matches_project_token(&token)
                                    || bridge.doc_of_path(&accept_path).as_deref()
                                        != Some(doc_id.as_str())
                                {
                                    return;
                                }
                                let (ids, unmatched) = bridge
                                    .live_review(&accept_path)
                                    .map(|r| resolve_snapshot_ids(&snapshots, &r.changes))
                                    .unwrap_or((Vec::new(), snapshots.len()));
                                if unmatched > 0 {
                                    crate::notices::error(
                                        t!("Overleaf Review"),
                                        t!("Some selected suggestions changed or could not be matched on Overleaf. Refresh and try again."),
                                        cx,
                                    );
                                }
                                if !ids.is_empty() {
                                    bridge.accept_changes(&accept_path, ids, cx);
                                }
                            });
                        }),
                    cx,
                );
            }
            ReviewAction::RejectAll => {
                let Some(token) = self.overleaf.read(cx).project_token() else {
                    return;
                };
                let Some(doc_id) = self.overleaf.read(cx).doc_of_path(&path) else {
                    return;
                };
                let editor_text = editor.read(cx).review_text(cx);
                let snapshots: Vec<lattice_core::overleaf_rt::TrackedChange> = self
                    .overleaf
                    .read(cx)
                    .live_review(&path)
                    .map(|review| {
                        review
                            .changes
                            .iter()
                            .filter(|c| is_drawable_change(&editor_text, c))
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default();
                let count = snapshots.len();
                if count == 0 {
                    return;
                }
                let bridge = self.overleaf.clone();
                let reject_path = path.clone();
                crate::confirm::ask(
                    crate::confirm::Confirm::new(t!("Reject all {0} Overleaf suggestions?", count))
                        .body(t!("Every pending suggestion in this file will be undone on Overleaf."))
                        .confirm_label(t!("Reject all"))
                        .destructive()
                        .on_confirm(move |_, cx| {
                            bridge.update(cx, |bridge, cx| {
                                if !bridge.matches_project_token(&token)
                                    || bridge.doc_of_path(&reject_path).as_deref()
                                        != Some(doc_id.as_str())
                                {
                                    return;
                                }
                                let (ids, unmatched) = bridge
                                    .live_review(&reject_path)
                                    .map(|r| resolve_snapshot_ids(&snapshots, &r.changes))
                                    .unwrap_or((Vec::new(), snapshots.len()));
                                if unmatched > 0 {
                                    crate::notices::error(
                                        t!("Overleaf Review"),
                                        t!("Some selected suggestions changed or could not be matched on Overleaf. Refresh and try again."),
                                        cx,
                                    );
                                }
                                if !ids.is_empty() {
                                    bridge.reject_changes(&reject_path, ids, cx);
                                }
                            });
                        }),
                    cx,
                );
            }
            ReviewAction::StepRemote(forward) => {
                let text = editor.read(cx).review_text(cx);
                let positions: Vec<i64> = self
                    .overleaf
                    .read(cx)
                    .live_review(&path)
                    .map(|review| {
                        let mut p: Vec<i64> = review
                            .changes
                            .iter()
                            .filter(|c| is_drawable_change(&text, c))
                            .map(|c| c.position)
                            .collect();
                        p.sort();
                        p
                    })
                    .unwrap_or_default();
                if positions.is_empty() {
                    return;
                }
                let head_byte = editor.read(cx).selection_offsets(cx).1;
                let head_utf16 = text[..head_byte.min(text.len())].encode_utf16().count() as i64;
                let target_utf16 = if *forward {
                    positions
                        .iter()
                        .copied()
                        .find(|&p| p > head_utf16)
                        .unwrap_or(positions[0])
                } else {
                    positions
                        .iter()
                        .copied()
                        .rev()
                        .find(|&p| p < head_utf16)
                        .unwrap_or(*positions.last().unwrap())
                };
                editor.update(cx, |panel, cx| {
                    panel.goto_utf16_offset(target_utf16, window, cx);
                });
            }
            ReviewAction::SetOverleafSync(enabled) => {
                self.toggle_overleaf_review_sync(*enabled, cx);
            }
            ReviewAction::RefreshOverleafCapability => {
                self.overleaf.update(cx, |bridge, cx| {
                    bridge.refresh_track_changes_capability(cx);
                });
            }
            ReviewAction::OpenOverleafSettings => {
                self.open_settings(Some(lattice_settings::SettingsTab::Overleaf), window, cx);
            }
            ReviewAction::MoveHunkToOverleaf { hunk_index } => {
                let Some(token) = self.overleaf.read(cx).project_token() else {
                    return;
                };
                let root = token.0.clone();
                let text = editor.read(cx).review_text(cx);
                let Some((base, all_hunks)) = crate::history::review_mode::store::try_store(cx)
                    .and_then(|st| st.read(cx).local_hunk_inputs(&root, &path, &text))
                else {
                    return;
                };
                let Some(hunk) = all_hunks.get(*hunk_index).cloned() else {
                    return;
                };
                promote_with_conflict_prompt(
                    self.overleaf.clone(),
                    token,
                    path,
                    Some(editor.downgrade()),
                    base,
                    text,
                    vec![hunk],
                    cx,
                );
            }
            ReviewAction::MoveFileToOverleaf { path: file_path } => {
                let Some(token) = self.overleaf.read(cx).project_token() else {
                    return;
                };
                let root = token.0.clone();
                let open_editor = self
                    .open_editors()
                    .into_iter()
                    .find(|e| e.read(cx).relative() == file_path.as_str());
                let text = match &open_editor {
                    Some(open) => open.read(cx).review_text(cx),
                    None => match lattice_core::project::read_file(&root, file_path) {
                        Ok(text) => normalize_lf(&text),
                        Err(err) => {
                            crate::notices::error(t!("Could not move edits to Overleaf"), err, cx);
                            return;
                        }
                    },
                };
                let Some((base, all_hunks)) = crate::history::review_mode::store::try_store(cx)
                    .and_then(|st| st.read(cx).local_hunk_inputs(&root, file_path, &text))
                else {
                    return;
                };
                if all_hunks.is_empty() {
                    return;
                }
                promote_with_conflict_prompt(
                    self.overleaf.clone(),
                    token,
                    file_path.clone(),
                    open_editor.as_ref().map(Entity::downgrade),
                    base,
                    text,
                    all_hunks,
                    cx,
                );
            }
            ReviewAction::MoveAllAgentEdits => {
                let Some(token) = self.overleaf.read(cx).project_token() else {
                    return;
                };
                let root = token.0.clone();
                let paths: Vec<String> = crate::history::review_mode::store::try_store(cx)
                    .map(|st| st.read(cx).agent_pending_paths(&root).into_iter().collect())
                    .unwrap_or_default();
                let targets = if paths.is_empty() { vec![path] } else { paths };
                let mut queue = std::collections::VecDeque::new();
                for target_path in targets {
                    let open_editor = self
                        .open_editors()
                        .into_iter()
                        .find(|e| e.read(cx).relative() == target_path.as_str());
                    queue.push_back(PendingPromote {
                        path: target_path,
                        editor: open_editor.as_ref().map(Entity::downgrade),
                        agent_only: true,
                    });
                }
                promote_file_queue(self.overleaf.clone(), token, queue, true, |_| {}, cx);
            }
            ReviewAction::Resolve(thread) => self.overleaf.update(cx, |bridge, cx| {
                bridge.set_thread_resolved(thread, true, cx)
            }),
            ReviewAction::DeleteThread(thread) => {
                let bridge = self.overleaf.clone();
                let thread = thread.clone();
                crate::confirm::ask(
                    crate::confirm::Confirm::new(t!("Delete this discussion?"))
                        .body(t!("Every message in the thread will be removed from Overleaf. This cannot be undone."))
                        .confirm_label(t!("Delete"))
                        .destructive()
                        .on_confirm(move |_, cx| {
                            bridge.update(cx, |bridge, cx| bridge.delete_thread(&thread, cx));
                        }),
                    cx,
                );
            }
            ReviewAction::ReplyWith { thread, content } => {
                self.overleaf.update(cx, |bridge, cx| {
                    bridge.reply_to_thread(thread, content.clone(), |_| {}, cx)
                })
            }
            ReviewAction::Reopen(thread) => self.overleaf.update(cx, |bridge, cx| {
                bridge.set_thread_resolved(thread, false, cx)
            }),
            ReviewAction::DeleteConfirmed(thread) => self
                .overleaf
                .update(cx, |bridge, cx| bridge.delete_thread(thread, cx)),
            ReviewAction::EditMessage {
                thread,
                message,
                content,
            } => self.overleaf.update(cx, |bridge, cx| {
                bridge.edit_message(thread, message, content.clone(), |_| {}, cx)
            }),
            ReviewAction::DeleteMessage { thread, message } => self
                .overleaf
                .update(cx, |bridge, cx| bridge.delete_message(thread, message, cx)),
            ReviewAction::Reply(thread) => {
                let thread = thread.clone();
                self.overleaf_collab
                    .update(cx, |panel, cx| panel.reply_to(thread, window, cx));
                self.reveal_tool("comments", window, cx);
            }
        }
    }

    /// The window's margin review mode (the palette's "Margin review: …").
    pub(crate) fn set_margin_mode(&mut self, mode: MarginMode, cx: &mut Context<Self>) {
        self.margin_mode = mode;
        super::menus::refresh(cx);
        for editor in self.open_editors() {
            editor.update(cx, |editor, cx| editor.set_margin_mode(mode, cx));
        }
        self.show_overleaf_review(cx);
    }
}

fn utf16_offset_to_byte(text: &str, target: i64) -> usize {
    if target <= 0 {
        return 0;
    }
    let mut u16_pos = 0i64;
    for (byte_idx, ch) in text.char_indices() {
        if u16_pos >= target {
            return byte_idx;
        }
        u16_pos += ch.len_utf16() as i64;
    }
    text.len()
}

fn is_drawable_change(text: &str, change: &lattice_core::overleaf_rt::TrackedChange) -> bool {
    if change.deletion {
        !change.text.is_empty()
    } else {
        let from = utf16_offset_to_byte(text, change.position);
        let to = utf16_offset_to_byte(
            text,
            change.position + change.text.encode_utf16().count() as i64,
        );
        from < to && text.get(from..to) == Some(change.text.as_str())
    }
}

mod promote;
mod toggle;
use promote::*;
