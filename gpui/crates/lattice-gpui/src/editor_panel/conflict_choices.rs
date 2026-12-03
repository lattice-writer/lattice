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
    AnyElement, App, Context, ElementId, Hsla, InteractiveElement as _, IntoElement as _,
    MouseButton, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    WeakEntity, Window, div, prelude::FluentBuilder as _, px,
};
use language::{Bias, Point, ToPoint as _};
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
            for row in start + 1..end {
                match marker(lines[row]) {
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

/// A side's name as the interface says it: the names Overleaf sync writes
/// are translated, Git's branch names are shown as they are.
fn side_name(name: &str, fallback: &str) -> SharedString {
    match name {
        "This Mac" => t!("This Mac").into(),
        "Overleaf" => t!("Overleaf").into(),
        "Last sync" => t!("Last sync").into(),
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
        }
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

    /// Whether any spot shows its choices, for a scenario.
    pub fn conflict_choices_shown(&self) -> bool {
        self.conflicts.choices
    }

    /// Whether the buffer holds a conflict start, for a scenario.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn buffer_has_markers_for_scenario(&self, cx: &App) -> bool {
        self.buffer.read(cx).text().contains(START)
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
        Piece::OursHeader => (ours_ink(cx), side_name(&info.ours, &t!("Current text"))),
        Piece::BaseHeader => (base_ink(cx), side_name(&info.base_name, &t!("Last sync"))),
        Piece::TheirsHeader => (
            theirs_ink(cx),
            side_name(&info.theirs, &t!("Incoming text")),
        ),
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
                .child(action(
                    "conflict-compare",
                    row,
                    t!("Compare").into(),
                    cx,
                    |window, cx| {
                        window.dispatch_action(Box::new(crate::shell::ResolveConflicts), cx)
                    },
                ))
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
mod tests {
    use super::*;

    const MARKED: &str = "Intro.\n<<<<<<< This Mac\nThe result never holds.\n||||||| Last sync\nThe result holds.\n=======\nThe result holds always.\n>>>>>>> Overleaf\nEnd.\n";

    fn apply(text: &str, choice: ConflictChoice) -> String {
        let hunk = conflict_hunks(text).remove(0);
        let (range, insert) = spot_edit(text, &hunk, choice);
        format!("{}{insert}{}", &text[..range.start], &text[range.end..])
    }

    #[test]
    fn keeps_each_side_never_the_last_synced_text() {
        assert_eq!(
            apply(MARKED, ConflictChoice::Ours),
            "Intro.\nThe result never holds.\nEnd.\n"
        );
        assert_eq!(
            apply(MARKED, ConflictChoice::Theirs),
            "Intro.\nThe result holds always.\nEnd.\n"
        );
        assert_eq!(
            apply(MARKED, ConflictChoice::Both),
            "Intro.\nThe result never holds.\nThe result holds always.\nEnd.\n"
        );
    }

    #[test]
    fn removes_a_spot_whose_kept_side_is_empty_line_break_and_all() {
        let text = "a\n<<<<<<< This Mac\n=======\ngone\n>>>>>>> Overleaf\nb";
        assert_eq!(apply(text, ConflictChoice::Ours), "a\nb");
        let last = "a\n<<<<<<< This Mac\nmine\n=======\ntheirs\n>>>>>>> Overleaf";
        assert_eq!(apply(last, ConflictChoice::Theirs), "a\ntheirs");
    }

    #[test]
    fn reads_each_marker_and_only_markers() {
        assert!(marker("<<<<<<< This Mac") == Some(Section::Ours));
        assert!(marker("||||||| Last sync") == Some(Section::Base));
        assert!(marker("=======") == Some(Section::Theirs));
        assert!(marker(">>>>>>> Overleaf") == Some(Section::End));
        assert!(marker("========").is_none());
        assert!(marker("text").is_none());
    }

    const TWO: &str = "a\n<<<<<<< This Mac\nmine\n||||||| Last sync\nold\nolder\n=======\ntheirs\n>>>>>>> Overleaf\nb\n<<<<<<< HEAD\n=======\nfeature line\n>>>>>>> feature\n";

    #[test]
    fn reads_each_spots_marker_rows_and_names() {
        assert_eq!(
            conflict_spots(TWO),
            vec![
                Spot {
                    start: 1,
                    base: Some(3),
                    middle: 6,
                    end: 8,
                    ours: "This Mac".into(),
                    base_name: "Last sync".into(),
                    theirs: "Overleaf".into(),
                },
                Spot {
                    start: 10,
                    base: None,
                    middle: 11,
                    end: 13,
                    ours: "HEAD".into(),
                    base_name: String::new(),
                    theirs: "feature".into(),
                },
            ]
        );
        assert!(conflict_spots("a\n<<<<<<< ours\nmine\n=======\ntheirs\nb").is_empty());
    }

    #[test]
    fn folds_markers_into_headers_and_the_base_away_until_opened() {
        let lines: Vec<&str> = TWO.split('\n').collect();
        let len = |row: u32| lines[row as usize].len() as u32;
        let spot = &conflict_spots(TWO)[0];
        let p = Point::new;
        assert_eq!(
            fold_plan(spot, false, len),
            vec![
                (p(1, 0)..p(1, 16), Piece::OursHeader),
                (p(2, 4)..p(5, 5), Piece::Hidden),
                (p(6, 0)..p(6, 7), Piece::TheirsHeader),
                (p(7, 6)..p(8, 16), Piece::Hidden),
            ]
        );
        assert_eq!(
            fold_plan(spot, true, len)[1],
            (p(3, 0)..p(3, 17), Piece::BaseHeader)
        );
        let empty_ours = &conflict_spots(TWO)[1];
        assert_eq!(
            fold_plan(empty_ours, false, len),
            vec![
                (p(10, 0)..p(10, 12), Piece::OursHeader),
                (p(11, 0)..p(11, 7), Piece::TheirsHeader),
                (p(12, 12)..p(13, 15), Piece::Hidden),
            ]
        );
    }

    #[test]
    fn tints_each_side_and_the_open_base_only() {
        let spot = &conflict_spots(TWO)[0];
        assert_eq!(
            row_tones(spot, false),
            vec![
                (1, Tone::OursHeader),
                (2, Tone::Ours),
                (6, Tone::TheirsHeader),
                (7, Tone::Theirs),
            ]
        );
        assert_eq!(
            row_tones(spot, true),
            vec![
                (1, Tone::OursHeader),
                (2, Tone::Ours),
                (3, Tone::BaseHeader),
                (4, Tone::Base),
                (5, Tone::Base),
                (6, Tone::TheirsHeader),
                (7, Tone::Theirs),
            ]
        );
    }

    #[test]
    fn every_fold_leaves_the_text_diff3() {
        // Folds change only what is drawn; each choice is the one edit.
        let spot = &conflict_spots(TWO)[0];
        let lines: Vec<&str> = TWO.split('\n').collect();
        let len = |row: u32| lines[row as usize].len() as u32;
        for (range, _) in fold_plan(spot, false, len) {
            assert!(range.start <= range.end);
            assert!(range.end.row <= spot.end);
        }
        assert_eq!(apply(TWO, ConflictChoice::Theirs).matches(START).count(), 1);
    }
}
