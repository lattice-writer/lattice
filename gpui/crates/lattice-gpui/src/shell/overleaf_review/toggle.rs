use super::promote::{PendingPromote, normalize_lf, promote_file_queue_checked};
use super::*;

type PendingMigrationFile = (
    String,
    Option<WeakEntity<EditorPanel>>,
    String,
    String,
    Vec<lattice_core::overleaf::LocalHunkInput>,
);

impl Shell {
    /// Toggle per-project Overleaf Review sync from either the Review Bar or
    /// Settings › Overleaf, checking all pending local tracked changes across
    /// the project before enabling.
    pub(crate) fn toggle_overleaf_review_sync(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if !enabled {
            self.overleaf.update(cx, |bridge, cx| {
                if let Err(reason) = bridge.set_sync_track_changes(false, cx) {
                    crate::notices::error(t!("Overleaf Review"), reason, cx);
                }
            });
            return;
        }
        let root = self.root(cx);
        let availability = self.overleaf.read(cx).track_changes_availability();
        if !availability.is_available() {
            let reason = availability
                .reason()
                .unwrap_or_else(|| t!("Overleaf Review sync is currently unavailable.").into());
            crate::notices::error(t!("Overleaf Review sync unavailable"), reason, cx);
            return;
        }
        let Some(root) = root else {
            let _ = self
                .overleaf
                .update(cx, |bridge, cx| bridge.set_sync_track_changes(true, cx));
            return;
        };
        let open_editors = self.open_editors();
        let mut pending: Vec<PendingMigrationFile> = Vec::new();
        let mut unpromotable_paths: Vec<String> = Vec::new();
        if let Some(store) = crate::history::review_mode::store::try_store(cx) {
            let changes = store.read(cx).changes(&root);
            for (p, change) in changes {
                if change != crate::history::review_mode::store::Change::Edited {
                    unpromotable_paths.push(p);
                    continue;
                }
                let open_editor = open_editors
                    .iter()
                    .find(|e| e.read(cx).relative() == p.as_str())
                    .cloned();
                let text = match &open_editor {
                    Some(open) => open.read(cx).review_text(cx),
                    None => match lattice_core::project::read_file(&root, &p) {
                        Ok(t) => normalize_lf(&t),
                        Err(_) => {
                            unpromotable_paths.push(p);
                            continue;
                        }
                    },
                };
                if let Some((base, hunks)) = store.read(cx).local_hunk_inputs(&root, &p, &text)
                    && !hunks.is_empty()
                {
                    pending.push((
                        p,
                        open_editor.as_ref().map(Entity::downgrade),
                        base,
                        text,
                        hunks,
                    ));
                } else {
                    unpromotable_paths.push(p);
                }
            }
        }
        let total_hunks: usize = pending.iter().map(|(_, _, _, _, h)| h.len()).sum();
        if total_hunks == 0 && unpromotable_paths.is_empty() {
            if let Err(reason) = self
                .overleaf
                .update(cx, |bridge, cx| bridge.set_sync_track_changes(true, cx))
            {
                crate::notices::error(t!("Overleaf Review sync unavailable"), reason, cx);
            }
            return;
        }
        let Some(token) = self.overleaf.read(cx).project_token() else {
            return;
        };
        if !unpromotable_paths.is_empty() {
            let bridge_keep = self.overleaf.clone();
            let token_keep = token.clone();
            let mut keep_paths: Vec<String> =
                pending.iter().map(|(p, _, _, _, _)| p.clone()).collect();
            keep_paths.extend(unpromotable_paths.iter().cloned());
            crate::confirm::ask(
                crate::confirm::Confirm::new(t!(
                    "You have local added or deleted files waiting for review"
                ))
                .body(t!(
                    "These added or deleted files cannot be moved as inline suggestions. Keep them as-is and only track new edits going forward, or cancel to review them locally first: {0}",
                    unpromotable_paths.join(", ")
                ))
                .confirm_label(t!("Track new edits only"))
                .on_confirm(move |_, cx| {
                    let valid = {
                        let b = bridge_keep.read(cx);
                        b.matches_project_token(&token_keep)
                            && b.track_changes_availability().is_available()
                            && !b.sync_track_changes_enabled()
                    };
                    if !valid {
                        return;
                    }
                    bridge_keep.update(cx, |bridge, cx| {
                        if let Err(reason) =
                            bridge.enable_sync_with_unpromoted(keep_paths.clone(), cx)
                        {
                            crate::notices::error(
                                t!("Overleaf Review sync unavailable"),
                                reason,
                                cx,
                            );
                        }
                    });
                })
                .on_replaced(|_| {}),
                cx,
            );
            return;
        }
        let pending_paths: Vec<(String, Option<WeakEntity<EditorPanel>>)> = pending
            .iter()
            .map(|(p, weak_editor, _, _, _)| (p.clone(), weak_editor.clone()))
            .collect();
        let file_count = pending.len();
        let title = if file_count == 1 && total_hunks == 1 {
            t!("You have 1 local tracked change in this file").to_string()
        } else if file_count == 1 {
            t!(
                "You have {0} local tracked changes in this file",
                total_hunks
            )
        } else {
            t!(
                "You have {0} local tracked changes in {1} files",
                total_hunks,
                file_count
            )
        };
        let bridge_confirm = self.overleaf.clone();
        let bridge_keep = self.overleaf.clone();
        let token_keep = token.clone();
        let keep_paths: Vec<String> = pending_paths.iter().map(|(p, _)| p.clone()).collect();
        crate::confirm::ask(
            crate::confirm::Confirm::new(title)
            .body(t!(
                "Move them to Overleaf as your suggestions now, or keep them as-is and only track new edits going forward?"
            ))
            .alternative(t!("Track new edits only"), move |_, cx| {
                let valid = {
                    let b = bridge_keep.read(cx);
                    b.matches_project_token(&token_keep)
                        && b.track_changes_availability().is_available()
                        && !b.sync_track_changes_enabled()
                };
                if !valid {
                    return;
                }
                bridge_keep.update(cx, |bridge, cx| {
                    if let Err(reason) =
                        bridge.enable_sync_with_unpromoted(keep_paths.clone(), cx)
                    {
                        crate::notices::error(t!("Overleaf Review sync unavailable"), reason, cx);
                    }
                });
            })
            .confirm_label(t!("Move to Overleaf"))
            .on_confirm(move |_, cx| {
                let still_valid = {
                    let b = bridge_confirm.read(cx);
                    b.matches_project_token(&token)
                        && b.track_changes_availability().is_available()
                        && !b.sync_track_changes_enabled()
                };
                if !still_valid {
                    return;
                }
                let mut queue = std::collections::VecDeque::new();
                for (p, weak_editor) in &pending_paths {
                    queue.push_back(PendingPromote {
                        path: p.clone(),
                        editor: weak_editor.clone(),
                        agent_only: false,
                    });
                }
                let failed = std::rc::Rc::new(std::cell::Cell::new(false));
                let failed_done = failed.clone();
                let finish_bridge = bridge_confirm.clone();
                let finish_token = token.clone();
                promote_file_queue_checked(
                    bridge_confirm.clone(),
                    token.clone(),
                    queue,
                    false,
                    failed,
                    move |cx| {
                        if !finish_bridge.read(cx).matches_project_token(&finish_token) {
                            return;
                        }
                        if failed_done.get() {
                            crate::notices::error(
                                t!("Overleaf Review"),
                                t!("Some edits could not be moved, so Overleaf Review sync stays off."),
                                cx,
                            );
                            return;
                        }
                        finish_bridge.update(cx, |bridge, cx| {
                            if let Err(reason) = bridge.set_sync_track_changes(true, cx) {
                                crate::notices::error(
                                    t!("Overleaf Review sync unavailable"),
                                    reason,
                                    cx,
                                );
                            }
                        });
                    },
                    cx,
                );
            })
            .on_replaced(|_| {}),
            cx,
        );
    }

    /// Toggle per-project "Move all Agent edits to Overleaf". Enabling while
    /// Agent edits are held locally routes them through conflict-checked
    /// promotion first so pending edits are never uploaded plain.
    pub(crate) fn toggle_overleaf_auto_move_agent_edits(
        &mut self,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if !enabled {
            self.overleaf
                .update(cx, |bridge, cx| bridge.set_auto_move_agent_edits(false, cx));
            return;
        }
        let Some(token) = self.overleaf.read(cx).project_token() else {
            self.overleaf
                .update(cx, |bridge, cx| bridge.set_auto_move_agent_edits(true, cx));
            return;
        };
        let sync_enabled = self.overleaf.read(cx).sync_track_changes_enabled();
        if !check_auto_move_agent_ready(&self.overleaf, &token, cx) {
            return;
        }
        let pending_paths: Vec<String> = if sync_enabled {
            crate::history::review_mode::store::try_store(cx)
                .map(|st| {
                    st.read(cx)
                        .agent_pending_paths(&token.0)
                        .into_iter()
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        if pending_paths.is_empty() {
            self.overleaf
                .update(cx, |bridge, cx| bridge.set_auto_move_agent_edits(true, cx));
            return;
        }
        let open_editors = self.open_editors();
        let changes_map: std::collections::HashMap<
            String,
            crate::history::review_mode::store::Change,
        > = crate::history::review_mode::store::try_store(cx)
            .map(|st| st.read(cx).changes(&token.0).into_iter().collect())
            .unwrap_or_default();
        let mut promotable: Vec<(String, Option<WeakEntity<EditorPanel>>)> = Vec::new();
        let mut unpromotable: Vec<String> = Vec::new();
        for p in pending_paths {
            if changes_map.get(&p).copied()
                != Some(crate::history::review_mode::store::Change::Edited)
            {
                unpromotable.push(p);
                continue;
            }
            let open_editor = open_editors
                .iter()
                .find(|e| e.read(cx).relative() == p.as_str())
                .cloned();
            let text = match &open_editor {
                Some(open) => Some(open.read(cx).review_text(cx)),
                None => lattice_core::project::read_file(&token.0, &p)
                    .ok()
                    .map(|t| normalize_lf(&t)),
            };
            let has_agent_hunks = text.as_deref().is_some_and(|text| {
                crate::history::review_mode::store::try_store(cx).is_some_and(|st| {
                    let st = st.read(cx);
                    st.local_hunk_inputs(&token.0, &p, text)
                        .is_some_and(|(_, hunks)| {
                            hunks
                                .iter()
                                .any(|h| st.is_agent_hunk(&token.0, &p, h.from, h.to))
                        })
                })
            });
            if has_agent_hunks {
                promotable.push((p, open_editor.as_ref().map(Entity::downgrade)));
            } else {
                unpromotable.push(p);
            }
        }
        if !unpromotable.is_empty() {
            crate::notices::error(
                t!("Overleaf Review"),
                t!(
                    "Accept or reject these local Agent changes first before turning on automatic Agent syncing: {0}",
                    unpromotable.join(", ")
                ),
                cx,
            );
            return;
        }
        let queue_items = promotable;
        let bridge = self.overleaf.clone();
        crate::confirm::ask(
            crate::confirm::Confirm::new(t!("Move pending Agent edits to Overleaf first?"))
                .body(t!(
                    "Some Agent edits are still waiting locally. Move them to Overleaf before turning on automatic Agent syncing, or keep them local until you move them."
                ))
                .cancel_label(t!("Keep auto-move off"))
                .confirm_label(t!("Move and turn on"))
                .on_confirm(move |_, cx| {
                    let valid = {
                        let b = bridge.read(cx);
                        b.matches_project_token(&token) && b.sync_track_changes_enabled()
                    };
                    if !valid || !check_auto_move_agent_ready(&bridge, &token, cx) {
                        return;
                    }
                    let mut queue = std::collections::VecDeque::new();
                    for (p, weak) in &queue_items {
                        queue.push_back(PendingPromote {
                            path: p.clone(),
                            editor: weak.clone(),
                            agent_only: true,
                        });
                    }
                    let finish_bridge = bridge.clone();
                    let finish_token = token.clone();
                    let failed = std::rc::Rc::new(std::cell::Cell::new(false));
                    let failed_done = failed.clone();
                    promote_file_queue_checked(
                        bridge.clone(),
                        token.clone(),
                        queue,
                        true,
                        failed,
                        move |cx| {
                            if failed_done.get() {
                                return;
                            }
                            let valid = {
                                let b = finish_bridge.read(cx);
                                b.matches_project_token(&finish_token)
                                    && b.sync_track_changes_enabled()
                            };
                            if !valid
                                || !check_auto_move_agent_ready(&finish_bridge, &finish_token, cx)
                            {
                                return;
                            }
                            let remaining: Vec<String> =
                                crate::history::review_mode::store::try_store(cx)
                                    .map(|st| {
                                        st.read(cx)
                                            .agent_pending_paths(&finish_token.0)
                                            .into_iter()
                                            .collect()
                                    })
                                    .unwrap_or_default();
                            if !remaining.is_empty() {
                                crate::notices::error(
                                    t!("Overleaf Review"),
                                    t!(
                                        "Accept or reject these local Agent changes first before turning on automatic Agent syncing: {0}",
                                        remaining.join(", ")
                                    ),
                                    cx,
                                );
                            } else {
                                finish_bridge.update(cx, |bridge, cx| {
                                    bridge.set_auto_move_agent_edits(true, cx);
                                });
                            }
                        },
                        cx,
                    );
                }),
            cx,
        );
    }
}
