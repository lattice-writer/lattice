//! Conflicts resolved where they are (`src/editor/conflict-choices.ts`):
//! each spot a merge could not decide (standard `<<<<<<<` markers, from an
//! Overleaf sync, Git or an Agent Undo) reads as two labelled blocks, the
//! way Zed and VS Code draw a merge conflict.
//!
//! The marker lines are folded, never rewritten: the buffer keeps the exact
//! diff3 text until a choice is made, so saving, syncing and every other
//! reader of the file see standard markers. Each start marker folds into a
//! header naming its side (`This Mac`, shown localised) with the choices
//! beside it, Keep this Mac, Keep Overleaf, Keep both and Compare (the
//! "Resolve conflicts…" dialog); the `=======` line folds into the other
//! side's header, and the end marker folds away into the line above it. The
//! diff3 base (`||||||| Last sync`, which Overleaf sync writes) is folded
//! away too until the header's Show last sync opens it. Each side's lines
//! carry a quiet tint of their own and the header a deeper one.
//!
//! Choosing rewrites only that spot, as one undoable edit; the file saves and
//! syncs as any edit does, and a sync holds a file back only while markers
//! are left in it. A read-only editor shows the headers without choices.
//!
//! The sides come from `history::conflicts`, the parser the resolver uses,
//! so the base section is never kept by either choice.

use std::{any::TypeId, ops::Range, sync::Arc};

use editor::{FoldPlaceholder, MultiBufferOffset, RowHighlightOptions, display_map::Crease};
use gpui::{
    AnyElement, App, Context, ElementId, Focusable as _, Hsla, InteractiveElement as _,
    IntoElement as _, MouseButton, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div,
    prelude::FluentBuilder as _, px,
};
use language::{Bias, Point, ToOffset as _, ToPoint as _};
use lattice_i18n::t;
use lattice_ui::{
    ActiveLattice as _, TextRole, TextRoleStyle as _,
    tokens::{FONT_WEIGHT_SEMIBOLD, RADIUS_COMPACT},
};

use super::EditorPanel;
use crate::history::conflicts::{ConflictChoice, ConflictHunk, conflict_hunks};

const START: &str = "<<<<<<<";

/// The type tag on every fold this layer makes, so taking them down never
/// touches a fold the writer made.
enum ConflictFolds {}

/// Each tint is its own row-highlight kind: Zed merges touching rows of one
/// kind into one colour.
enum OursHeader {}
enum OursRows {}
enum BaseHeader {}
enum BaseRows {}
enum TheirsHeader {}
enum TheirsRows {}

/// What the layer has on screen.
#[derive(Default)]
pub(super) struct ConflictLayer {
    /// Headers and tints are up.
    painted: bool,
    /// The choices are up too (the file may be edited).
    choices: bool,
    /// The spots whose last-synced text is open, by their start marker.
    expanded: Vec<language::Anchor>,
    /// Each spot's marker text as it was painted, by spot: what an edit
    /// that the writer could not see takes from it is put back.
    guards: Vec<Vec<Guard>>,
    /// What the last edits took from the guards, waiting to be put back if
    /// the writer made them in this editor.
    pending: Vec<(Range<language::Anchor>, String)>,
    /// The editor's transactions, watched once a spot is painted.
    edits: Option<gpui::Subscription>,
    /// The next paint follows a restore: the guards it compares against
    /// were read from the damaged text, so it records them afresh only.
    restoring: bool,
}

/// A stretch of marker text, with the line breaks that hold it on lines of
/// its own, and what it read when painted.
struct Guard {
    range: Range<language::Anchor>,
    text: String,
}

/// The sides' tints (`.cm-conflict-ours`, `.cm-conflict-theirs`): this
/// side in the success ink, the other in the info ink, at the status soft
/// share for the lines and a deeper one for the header.
const SOFT: f32 = 0.10;
const HEADER: f32 = 0.20;

fn ours_ink(cx: &App) -> Hsla {
    cx.palette().success
}

fn theirs_ink(cx: &App) -> Hsla {
    cx.palette().info
}

fn base_ink(cx: &App) -> Hsla {
    cx.palette().text_secondary
}

fn ours_header(cx: &App) -> Hsla {
    ours_ink(cx).opacity(HEADER)
}

fn ours_rows(cx: &App) -> Hsla {
    ours_ink(cx).opacity(SOFT)
}

fn base_header(cx: &App) -> Hsla {
    base_ink(cx).opacity(HEADER * 0.6)
}

fn base_rows(cx: &App) -> Hsla {
    base_ink(cx).opacity(SOFT * 0.6)
}

fn theirs_header(cx: &App) -> Hsla {
    theirs_ink(cx).opacity(HEADER)
}

fn theirs_rows(cx: &App) -> Hsla {
    theirs_ink(cx).opacity(SOFT)
}

/// The part of a spot a marker line opens, or None for a line of text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Ours,
    Base,
    Theirs,
    End,
}

fn marker(line: &str) -> Option<Section> {
    let (marker, rest) = (line.get(..7)?, line.get(7..)?);
    if !(rest.is_empty() || rest.starts_with(' ')) {
        return None;
    }
    match marker {
        "<<<<<<<" => Some(Section::Ours),
        "|||||||" => Some(Section::Base),
        "=======" => Some(Section::Theirs),
        ">>>>>>>" => Some(Section::End),
        _ => None,
    }
}

/// The name a marker line carries after its seven characters.
fn marker_name(line: &str) -> String {
    line.get(7..).unwrap_or_default().trim().to_string()
}

/// One spot's marker rows (0-based) and the names its markers carry.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Spot {
    start: u32,
    base: Option<u32>,
    middle: u32,
    end: u32,
    ours: String,
    base_name: String,
    theirs: String,
}

/// The spots in `text`, read as `history::conflicts` reads them: a spot it
/// does not take (unterminated, nested) is text here too.
fn conflict_spots(text: &str) -> Vec<Spot> {
    let lines: Vec<&str> = text.split('\n').collect();
    conflict_hunks(text)
        .iter()
        .filter_map(|hunk| {
            let start = hunk.line - 1;
            let end = start + hunk.rows - 1;
            let mut section = Section::Ours;
            let (mut base, mut middle) = (None, None);
            for (row, line) in lines.iter().enumerate().take(end).skip(start + 1) {
                match marker(line) {
                    Some(Section::Base) if section == Section::Ours => {
                        base = Some(row);
                        section = Section::Base;
                    }
                    Some(Section::Theirs) if section != Section::Theirs => {
                        middle = Some(row);
                        section = Section::Theirs;
                    }
                    _ => {}
                }
            }
            let middle = middle?;
            Some(Spot {
                start: start as u32,
                base: base.map(|row| row as u32),
                middle: middle as u32,
                end: end as u32,
                ours: marker_name(lines[start]),
                base_name: base.map(|row| marker_name(lines[row])).unwrap_or_default(),
                theirs: marker_name(lines[end]),
            })
        })
        .collect()
}

/// What a fold shows in place of its marker text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Piece {
    OursHeader,
    BaseHeader,
    TheirsHeader,
    /// Folded into the line above, showing nothing.
    Hidden,
}

/// The folds a spot takes: each marker row's text becomes its header, and
/// the end marker (and the base, while closed) folds into the line above,
/// from that line's end, so its rows leave the screen.
fn fold_plan(
    spot: &Spot,
    expanded: bool,
    line_len: impl Fn(u32) -> u32,
) -> Vec<(Range<Point>, Piece)> {
    let row = |row: u32| Point::new(row, 0)..Point::new(row, line_len(row));
    let tail = |from: u32, to: u32| Point::new(from, line_len(from))..Point::new(to, line_len(to));
    let mut plan = vec![(row(spot.start), Piece::OursHeader)];
    if let Some(base) = spot.base {
        if expanded {
            plan.push((row(base), Piece::BaseHeader));
        } else {
            plan.push((tail(base - 1, spot.middle - 1), Piece::Hidden));
        }
    }
    plan.push((row(spot.middle), Piece::TheirsHeader));
    plan.push((tail(spot.end - 1, spot.end), Piece::Hidden));
    plan
}

/// The tint each row of a spot takes; the rows folded away take none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tone {
    OursHeader,
    Ours,
    BaseHeader,
    Base,
    TheirsHeader,
    Theirs,
}

fn row_tones(spot: &Spot, expanded: bool) -> Vec<(u32, Tone)> {
    let mut tones = vec![(spot.start, Tone::OursHeader)];
    let ours_end = spot.base.unwrap_or(spot.middle);
    tones.extend((spot.start + 1..ours_end).map(|row| (row, Tone::Ours)));
    if let Some(base) = spot.base.filter(|_| expanded) {
        tones.push((base, Tone::BaseHeader));
        tones.extend((base + 1..spot.middle).map(|row| (row, Tone::Base)));
    }
    tones.push((spot.middle, Tone::TheirsHeader));
    tones.extend((spot.middle + 1..spot.end).map(|row| (row, Tone::Theirs)));
    tones
}

/// The stretches each spot's guards cover: each run of marker rows (the
/// base's lines too while it is folded away) with the line break before it
/// and the one after it, so neither joining a line onto a marker nor typing
/// on a header row goes unseen. A run that starts the file, or follows the
/// previous spot's end marker, starts at its own row; typing at an edge
/// that is a line of text stays outside.
fn guard_ranges(
    spots: &[Spot],
    expanded: &[bool],
    line_len: impl Fn(u32) -> u32,
    last_row: u32,
) -> Vec<Vec<(Range<Point>, Bias, Bias)>> {
    let mut guarded: Vec<Vec<u32>> = Vec::new();
    for (spot, &expanded) in spots.iter().zip(expanded) {
        let mut rows = vec![spot.start];
        if let Some(base) = spot.base {
            if expanded {
                rows.push(base);
            } else {
                rows.extend(base..spot.middle);
            }
        }
        rows.extend([spot.middle, spot.end]);
        guarded.push(rows);
    }
    let is_guarded = |row: u32| guarded.iter().flatten().any(|&guarded| guarded == row);
    guarded
        .iter()
        .map(|rows| {
            let mut runs: Vec<(u32, u32)> = Vec::new();
            for &row in rows {
                match runs.last_mut() {
                    Some((_, last)) if *last + 1 == row => *last = row,
                    _ => runs.push((row, row)),
                }
            }
            runs.into_iter()
                .map(|(first, last)| {
                    let (start, start_bias) = if first == 0 || is_guarded(first - 1) {
                        (Point::new(first, 0), Bias::Left)
                    } else {
                        (Point::new(first - 1, line_len(first - 1)), Bias::Right)
                    };
                    let (end, end_bias) = if last < last_row {
                        (Point::new(last + 1, 0), Bias::Left)
                    } else {
                        (Point::new(last, line_len(last)), Bias::Right)
                    };
                    (start..end, start_bias, end_bias)
                })
                .collect()
        })
        .collect()
}

/// Which of a spot's guards to put back: those an edit changed, unless it
/// changed every one, which is the whole spot taken on purpose.
fn damaged_to_restore(recorded: &[&str], now: &[String]) -> Vec<usize> {
    let damaged: Vec<usize> = (0..recorded.len())
        .filter(|&index| now.get(index).map(String::as_str) != Some(recorded[index]))
        .collect();
    if damaged.len() == recorded.len() {
        Vec::new()
    } else {
        damaged
    }
}

/// A side's name as the interface says it: the names Overleaf sync writes
/// are translated, Git's branch names are shown as they are.
fn side_name(name: &str, fallback: &str) -> SharedString {
    match name {
        "This Mac" => t!("This Mac").into(),
        "Overleaf" => t!("Overleaf").into(),
        "Last sync" => t!("Last sync").into(),
        "current" => t!("Current text").into(),
        "before agent" => t!("Before the agent").into(),
        "" => SharedString::from(fallback.to_string()),
        other => SharedString::from(other.to_string()),
    }
}

/// What a header needs to draw itself and act on its spot.
#[derive(Clone)]
struct HeaderInfo {
    panel: WeakEntity<EditorPanel>,
    row: u32,
    ours: String,
    theirs: String,
    base_name: String,
    has_base: bool,
    expanded: bool,
    editable: bool,
}

impl EditorPanel {
    /// Put the headers, choices and tints on the buffer's spots, or take
    /// them down when none is left.
    pub(crate) fn paint_conflicts(&mut self, cx: &mut Context<Self>) {
        let damage = self.damaged_markers(cx);
        if std::mem::take(&mut self.conflicts.restoring) {
            self.conflicts.pending.clear();
        } else if !damage.is_empty() {
            self.conflicts.pending = damage;
        }
        let text = self.buffer.read(cx).text();
        let spots = if text.contains(START) {
            conflict_spots(&text)
        } else {
            Vec::new()
        };
        if spots.is_empty() && !self.conflicts.painted {
            return;
        }
        let editable = !self.editor.read(cx).read_only(cx);
        if self.conflicts.edits.is_none() {
            self.conflicts.edits = Some(cx.subscribe(
                &self.editor,
                |this, _, event: &editor::EditorEvent, cx| {
                    if let editor::EditorEvent::Edited { transaction_id } = event {
                        this.restore_markers(*transaction_id, cx);
                    }
                },
            ));
        }
        self.conflicts.painted = !spots.is_empty();
        self.conflicts.choices = editable && !spots.is_empty();
        let buffer = self.buffer.read(cx).snapshot();
        self.conflicts.expanded.retain(|anchor| {
            let row = anchor.to_point(&buffer).row;
            spots
                .iter()
                .any(|spot| spot.start == row && spot.base.is_some())
        });
        let lines: Vec<&str> = text.split('\n').collect();
        let line_len = |row: u32| lines.get(row as usize).map_or(0, |line| line.len() as u32);
        let panel = cx.entity().downgrade();
        let mut creases = Vec::new();
        let mut tones = Vec::new();
        let mut opened = Vec::new();
        for spot in &spots {
            let expanded = self
                .conflicts
                .expanded
                .iter()
                .any(|anchor| anchor.to_point(&buffer).row == spot.start);
            let info = HeaderInfo {
                panel: panel.clone(),
                row: spot.start,
                ours: spot.ours.clone(),
                theirs: spot.theirs.clone(),
                base_name: spot.base_name.clone(),
                has_base: spot.base.is_some(),
                expanded,
                editable,
            };
            for (range, piece) in fold_plan(spot, expanded, line_len) {
                creases.push(Crease::simple(range, placeholder(piece, info.clone())));
            }
            tones.extend(row_tones(spot, expanded));
            opened.push(expanded);
        }
        let last_row = lines.len().saturating_sub(1) as u32;
        self.conflicts.guards = if editable {
            guard_ranges(&spots, &opened, line_len, last_row)
                .into_iter()
                .map(|ranges| {
                    ranges
                        .into_iter()
                        .map(|(range, start_bias, end_bias)| {
                            let (start, end) = (
                                buffer.point_to_offset(range.start),
                                buffer.point_to_offset(range.end),
                            );
                            Guard {
                                range: buffer.anchor_at(start, start_bias)
                                    ..buffer.anchor_at(end, end_bias),
                                text: text[start..end].to_string(),
                            }
                        })
                        .collect()
                })
                .collect()
        } else {
            Vec::new()
        };
        self.editor.update(cx, |editor, cx| {
            let end = editor.buffer().read(cx).len(cx);
            editor.remove_folds_with_type(
                &[MultiBufferOffset(0)..end],
                TypeId::of::<ConflictFolds>(),
                false,
                cx,
            );
            editor
                .display_map
                .update(cx, |map, cx| map.fold(creases, cx));
            editor.clear_row_highlights::<OursHeader>();
            editor.clear_row_highlights::<OursRows>();
            editor.clear_row_highlights::<BaseHeader>();
            editor.clear_row_highlights::<BaseRows>();
            editor.clear_row_highlights::<TheirsHeader>();
            editor.clear_row_highlights::<TheirsRows>();
            let snapshot = editor.buffer().read(cx).snapshot(cx);
            let options = RowHighlightOptions {
                autoscroll: false,
                include_gutter: false,
            };
            for (row, tone) in tones {
                let start = snapshot.anchor_before(Point::new(row, 0));
                let end =
                    snapshot.anchor_after(snapshot.clip_point(Point::new(row + 1, 0), Bias::Left));
                let range = start..end;
                match tone {
                    Tone::OursHeader => {
                        editor.highlight_rows::<OursHeader>(range, ours_header, options, cx)
                    }
                    Tone::Ours => editor.highlight_rows::<OursRows>(range, ours_rows, options, cx),
                    Tone::BaseHeader => {
                        editor.highlight_rows::<BaseHeader>(range, base_header, options, cx)
                    }
                    Tone::Base => editor.highlight_rows::<BaseRows>(range, base_rows, options, cx),
                    Tone::TheirsHeader => {
                        editor.highlight_rows::<TheirsHeader>(range, theirs_header, options, cx)
                    }
                    Tone::Theirs => {
                        editor.highlight_rows::<TheirsRows>(range, theirs_rows, options, cx)
                    }
                }
            }
            cx.notify();
        });
    }

    /// The marker text the edits since the last paint took from a spot
    /// without taking the whole spot (a Backspace at the start of a side's
    /// first line joins it to the folded header; a Delete before a folded end
    /// marker takes it), with what it read. An edit that takes every marker
    /// of a spot (a choice, a select-all, a resolved file read again) takes
    /// nothing here.
    fn damaged_markers(&mut self, cx: &App) -> Vec<(Range<language::Anchor>, String)> {
        let guards = std::mem::take(&mut self.conflicts.guards);
        let buffer = self.buffer.read(cx).snapshot();
        let mut damage = Vec::new();
        for spot in &guards {
            let now: Vec<String> = spot
                .iter()
                .map(|guard| buffer.text_for_range(guard.range.clone()).collect())
                .collect();
            let recorded: Vec<&str> = spot.iter().map(|guard| guard.text.as_str()).collect();
            for index in damaged_to_restore(&recorded, &now) {
                damage.push((spot[index].range.clone(), spot[index].text.clone()));
            }
        }
        damage
    }

    /// The editor ended `transaction`: put back the marker text it took,
    /// in the same undo step. Only an edit the writer made here does this:
    /// an Undo or a Redo, and an edit from outside the editor (a reload, an
    /// Overleaf or Agent change), are let be, and so is anything the
    /// transaction did not touch.
    pub(super) fn restore_markers(
        &mut self,
        transaction: language::TransactionId,
        cx: &mut Context<Self>,
    ) {
        let pending = std::mem::take(&mut self.conflicts.pending);
        let buffer = self.buffer.read(cx);
        // An Undo or a Redo leaves the redo stack standing; a new edit
        // clears it.
        if pending.is_empty()
            || buffer.peek_redo_stack().is_some()
            || self.editor.read(cx).read_only(cx)
        {
            return;
        }
        let snapshot = buffer.snapshot();
        let edited: Vec<Range<usize>> = buffer
            .edited_ranges_for_transaction_id::<usize>(transaction)
            .collect();
        let edits: Vec<(Range<usize>, String)> = pending
            .into_iter()
            .map(|(range, text)| {
                (
                    range.start.to_offset(&snapshot)..range.end.to_offset(&snapshot),
                    text,
                )
            })
            .filter(|(range, _)| {
                edited
                    .iter()
                    .any(|edit| edit.start <= range.end && range.start <= edit.end)
            })
            .collect();
        if edits.is_empty() {
            return;
        }
        self.conflicts.restoring = true;
        self.buffer
            .update(cx, |buffer, cx| buffer.edit(edits, None, cx));
    }

    /// Whether any spot shows its choices, for a scenario.
    pub fn conflict_choices_shown(&self) -> bool {
        self.conflicts.choices
    }

    /// Whether the buffer holds a conflict start, for a scenario.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn buffer_has_markers_for_scenario(&self, cx: &App) -> bool {
        self.buffer.read(cx).text().contains(START)
    }

    /// A Backspace at the start of the first spot's first line, as the key
    /// does it, for a scenario.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn backspace_into_first_marker_for_scenario(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.buffer.read(cx).text();
        let Some(spot) = conflict_spots(&text).into_iter().next() else {
            return;
        };
        let offset = self
            .buffer
            .read(cx)
            .snapshot()
            .point_to_offset(Point::new(spot.start + 1, 0));
        self.editor.update(cx, |editor, cx| {
            editor.change_selections(Default::default(), window, cx, |selections| {
                selections.select_ranges([MultiBufferOffset(offset)..MultiBufferOffset(offset)])
            });
            editor.backspace(&editor::actions::Backspace, window, cx);
        });
    }

    /// Keep mine on the first spot, as its button does, for a scenario.
    pub fn keep_mine_for_scenario(&mut self, cx: &mut Context<Self>) {
        let text = self.buffer.read(cx).text();
        if let Some(hunk) = conflict_hunks(&text).first() {
            self.choose_conflict((hunk.line - 1) as u32, ConflictChoice::Ours, cx);
        }
    }

    /// Open or close the last-synced text of the spot starting on `row`.
    fn toggle_last_sync(&mut self, row: u32, cx: &mut Context<Self>) {
        let buffer = self.buffer.read(cx).snapshot();
        let open = self
            .conflicts
            .expanded
            .iter()
            .position(|anchor| anchor.to_point(&buffer).row == row);
        match open {
            Some(index) => {
                self.conflicts.expanded.remove(index);
            }
            None => self
                .conflicts
                .expanded
                .push(buffer.anchor_before(Point::new(row, 0))),
        }
        self.paint_conflicts(cx);
    }

    /// Resolve the spot starting on `row` with `choice`; nothing when no
    /// spot starts there any more.
    pub(super) fn choose_conflict(
        &mut self,
        row: u32,
        choice: ConflictChoice,
        cx: &mut Context<Self>,
    ) {
        let text = self.buffer.read(cx).text();
        let Some(hunk) = conflict_hunks(&text)
            .into_iter()
            .find(|hunk| hunk.line - 1 == row as usize)
        else {
            return;
        };
        let (range, insert) = spot_edit(&text, &hunk, choice);
        self.editor.update(cx, |editor, cx| {
            editor.buffer().update(cx, |buffer, cx| {
                // Its own undo step, never merged with typing on either side.
                buffer.finalize_last_transaction(cx);
                buffer.edit(
                    [(
                        MultiBufferOffset(range.start)..MultiBufferOffset(range.end),
                        insert,
                    )],
                    None,
                    cx,
                );
                buffer.finalize_last_transaction(cx);
            });
        });
    }
}

/// The fold's stand-in for `piece`. Clicks on it stay off the text under it.
fn placeholder(piece: Piece, info: HeaderInfo) -> FoldPlaceholder {
    FoldPlaceholder {
        render: Arc::new(move |_, _, cx| render_piece(piece, &info, cx)),
        constrain_width: false,
        merge_adjacent: false,
        type_tag: Some(TypeId::of::<ConflictFolds>()),
        collapsed_text: None,
    }
}

fn render_piece(piece: Piece, info: &HeaderInfo, cx: &mut App) -> AnyElement {
    let (ink, name) = match piece {
        Piece::Hidden => return gpui::Empty.into_any_element(),
        Piece::OursHeader => (ours_ink(cx), side_name(&info.ours, t!("Current text"))),
        Piece::BaseHeader => (base_ink(cx), side_name(&info.base_name, t!("Last sync"))),
        Piece::TheirsHeader => (theirs_ink(cx), side_name(&info.theirs, t!("Incoming text"))),
    };
    let row = info.row;
    let header = div()
        .id(ElementId::NamedInteger(
            SharedString::from(format!("conflict-header-{piece:?}")),
            row as u64,
        ))
        .flex()
        .items_center()
        .gap(px(6.))
        .text_role(TextRole::Caption, cx)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(div().size(px(6.)).rounded_full().bg(ink))
        .child(
            div()
                .font_weight(FONT_WEIGHT_SEMIBOLD)
                .text_color(ink)
                .child(name),
        );
    if piece != Piece::OursHeader {
        return header.into_any_element();
    }
    let choose = |choice: ConflictChoice| {
        let panel = info.panel.clone();
        move |_: &mut Window, cx: &mut App| {
            panel
                .update(cx, |panel, cx| panel.choose_conflict(row, choice, cx))
                .ok();
        }
    };
    let keep_ours = match info.ours.as_str() {
        "This Mac" => t!("Keep this Mac").into(),
        _ => SharedString::from(t!("Keep mine").to_string()),
    };
    let keep_theirs = match info.theirs.as_str() {
        "Overleaf" => t!("Keep Overleaf").into(),
        _ => SharedString::from(t!("Keep theirs").to_string()),
    };
    let toggle = {
        let panel = info.panel.clone();
        move |_: &mut Window, cx: &mut App| {
            panel
                .update(cx, |panel, cx| panel.toggle_last_sync(row, cx))
                .ok();
        }
    };
    header
        .when(info.editable, |header| {
            header
                .child(separator(cx))
                .child(action(
                    "conflict-ours",
                    row,
                    keep_ours,
                    cx,
                    choose(ConflictChoice::Ours),
                ))
                .child(action(
                    "conflict-theirs",
                    row,
                    keep_theirs,
                    cx,
                    choose(ConflictChoice::Theirs),
                ))
                .child(action(
                    "conflict-both",
                    row,
                    t!("Keep both").into(),
                    cx,
                    choose(ConflictChoice::Both),
                ))
                .child(action("conflict-compare", row, t!("Compare").into(), cx, {
                    let panel = info.panel.clone();
                    move |window: &mut Window, cx: &mut App| {
                        // The dialog's action reaches the window's shell
                        // from the editor; a click on a header moves no
                        // focus, so it is put there first.
                        if let Some(focus) = panel
                            .upgrade()
                            .map(|panel| panel.read(cx).editor.focus_handle(cx))
                        {
                            window.focus(&focus, cx);
                        }
                        window.dispatch_action(Box::new(crate::shell::ResolveConflicts), cx)
                    }
                }))
        })
        .when(info.has_base, |header| {
            let label = if info.expanded {
                t!("Hide last sync")
            } else {
                t!("Show last sync")
            };
            header.child(separator(cx)).child(action(
                "conflict-base",
                row,
                label.into(),
                cx,
                toggle,
            ))
        })
        .into_any_element()
}

fn separator(cx: &App) -> impl gpui::IntoElement {
    div().w(px(1.)).h(px(12.)).bg(cx.palette().line)
}

/// A choice in a header: a text button in the secondary ink that lifts to
/// the text ink on a hover wash, as the editor's other inline controls do.
fn action(
    id: &'static str,
    row: u32,
    label: SharedString,
    cx: &App,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> impl gpui::IntoElement {
    let palette = cx.palette();
    let (text, hover, hover_ink) = (palette.text_secondary, palette.hover, palette.text);
    div()
        .id(ElementId::NamedInteger(id.into(), row as u64))
        .px(px(6.))
        .rounded(RADIUS_COMPACT)
        .text_color(text)
        .cursor_pointer()
        .hover(move |style| style.bg(hover).text_color(hover_ink))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(label)
}

/// The byte range a spot covers in `text` (its trailing line break
/// included) and what a choice leaves in its place.
fn spot_edit(
    text: &str,
    hunk: &ConflictHunk,
    choice: ConflictChoice,
) -> (std::ops::Range<usize>, String) {
    let first = hunk.line - 1;
    let mut start = 0;
    let mut end = text.len();
    let mut offset = 0;
    for (row, line) in text.split('\n').enumerate() {
        if row == first {
            start = offset;
        }
        offset += line.len() + 1;
        if row == first + hunk.rows - 1 {
            end = offset.min(text.len());
            break;
        }
    }
    let lines: Vec<&String> = match choice {
        ConflictChoice::Ours => hunk.ours.iter().collect(),
        ConflictChoice::Theirs => hunk.theirs.iter().collect(),
        ConflictChoice::Both => hunk.ours.iter().chain(&hunk.theirs).collect(),
    };
    if lines.is_empty() {
        return (start..end, String::new());
    }
    let ends_line = text[..end].ends_with('\n');
    let mut insert = lines
        .iter()
        .map(|line| line.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    if ends_line {
        insert.push('\n');
    }
    (start..end, insert)
}

#[cfg(test)]
mod tests;
