//! The source editor's pointer beyond Zed's own: a ⌘-click (Ctrl-click off
//! macOS) on a label, citation key, `\input` or figure goes to its
//! definition (`definition.rs`), as the Tauri app's editor's click handler
//! does, and in a Typst file on an `#include`, `#import` or `image` path or
//! a name a `#let` defines; anywhere else it adds a cursor, as CodeMirror's
//! ⌘-click does (Zed's `multi_cursor_modifier` is ⌘ here), and asks TexLab
//! where it is installed. In a Typst file, holding ⌘ underlines what a click
//! there would open. A right-click opens the editing menu.
//!
//! Right-click in the Tauri app is WebKit's own menu over the text: Cut,
//! Copy and Paste, which the GPUI app draws as its own menu with Select All,
//! the editing items of that menu, in the macOS menu bar's words (Zed's
//! menu needs a Zed project, so it never opens here). A right-click outside the selection puts the caret at
//! the pointer first, as WebKit's does. On a word the spell check marks, the
//! menu opens with what a macOS text view offers there: the checker's
//! guesses (or No Guesses Found), Ignore Spelling and Learn Spelling, above
//! the editing items.

use editor::{
    MultiBufferOffset, SelectionEffects, ToOffset as _,
    actions::{Copy, Cut, Paste, SelectAll},
};
use gpui::{
    Context, Div, Focusable as _, HoverListenerMode, Hsla, InteractiveElement as _, Modifiers,
    ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement as _,
    Stateful, StatefulInteractiveElement as _, Window,
};
use lattice_editor::{
    decorations::{Mark, MarkStyle, Underline},
    spelling::Misspelling,
};
use lattice_i18n::tc;
use lattice_ui::ActiveLattice as _;
use lattice_ui::components::{ContextMenu, Menu, MenuAction};

use super::{EditorPanel, definition::Definition};

/// The decoration layer the ⌘-hold underline writes.
const LINK_LAYER: &str = "definition-link";

impl EditorPanel {
    /// The source's ⌘-click and right-click, on its element.
    pub(super) fn source_pointer(
        &self,
        element: Stateful<Div>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let menu = ContextMenu::<Option<SpellingMenu>>::keyed("editor-source-menu", window, cx);
        let opener = menu.clone();
        let editor = self.editor().clone();
        element
            .capture_any_mouse_down(
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    let at = event.position;
                    if this.over_margin_review(at) {
                        return;
                    }
                    match event.button {
                        MouseButton::Left
                            if event.modifiers.secondary(cx) && event.click_count == 1 =>
                        {
                            let offset = this
                                .lattice
                                .update(cx, |lattice, cx| lattice.character_at(at, window, cx));
                            if let Some(offset) = offset
                                && this.go_to_definition(offset, cx) == Definition::Found
                            {
                                cx.stop_propagation();
                                // The file it opens takes the keyboard, so
                                // ⌘ coming up is never heard here.
                                this.underline_definition(Modifiers::default(), window, cx);
                            }
                        }
                        MouseButton::Right => {
                            cx.stop_propagation();
                            this.caret_to_pointer(at, window, cx);
                            let spelling = this.spelling_menu_at(at, window, cx);
                            opener.update(cx, |menu, cx| menu.open(at, spelling, window, cx));
                        }
                        _ => {}
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                this.pointer = Some(event.position);
                this.underline_definition(event.modifiers, window, cx);
            }))
            .on_modifiers_changed(
                cx.listener(|this, event: &ModifiersChangedEvent, window, cx| {
                    this.underline_definition(event.modifiers, window, cx);
                }),
            )
            // A move off the source is not one of its moves: the underline
            // goes with the pointer, and ⌘ pressed again elsewhere marks
            // nothing. Typing under a still pointer is no leaving.
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                if !hovered {
                    this.pointer = None;
                    this.underline_definition(Modifiers::default(), window, cx);
                }
            }))
            .children(ContextMenu::layer(
                &menu,
                window,
                cx,
                move |menu, spelling, _, cx| {
                    let menu = match spelling {
                        Some(spelling) => spelling.items(menu),
                        None => menu,
                    };
                    let focus = editor.focus_handle(cx);
                    let text = editor.read(cx);
                    let snapshot = text.buffer().read(cx).snapshot(cx);
                    let selection = text.selections.newest_anchor();
                    let selected =
                        selection.start.to_offset(&snapshot) != selection.end.to_offset(&snapshot);
                    menu.item(
                        MenuAction::dispatch_on(
                            tc!("macOS menu bar", "Cut"),
                            Box::new(Cut),
                            focus.clone(),
                        )
                        .disabled(!selected),
                    )
                    .item(
                        MenuAction::dispatch_on(
                            tc!("macOS menu bar", "Copy"),
                            Box::new(Copy),
                            focus.clone(),
                        )
                        .disabled(!selected),
                    )
                    .item(MenuAction::dispatch_on(
                        tc!("macOS menu bar", "Paste"),
                        Box::new(Paste),
                        focus.clone(),
                    ))
                    .separator()
                    .item(MenuAction::dispatch_on(
                        tc!("macOS menu bar", "Select All"),
                        Box::new(SelectAll),
                        focus,
                    ))
                },
            ))
    }

    /// Underline the path or name under the pointer while ⌘ is held, so the
    /// ⌘-click's target shows before it is taken.
    fn underline_definition(
        &mut self,
        modifiers: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let span = match (modifiers.secondary(cx), self.pointer) {
            (true, Some(position)) if lattice_core::project::is_typst_path(self.relative()) => {
                let offset = self
                    .lattice
                    .update(cx, |lattice, cx| lattice.character_at(position, window, cx));
                let text = self.editor().read(cx).buffer().read(cx).snapshot(cx).text();
                let mut paths = Vec::new();
                super::definition::project_paths(self.project.read(cx).files(), &mut paths);
                let relative = self.relative().to_string();
                offset.and_then(|offset| {
                    lattice_editor::typst::clickable_span_at(&text, offset, &relative, &paths)
                })
            }
            _ => None,
        };
        if span == self.link_span {
            return;
        }
        self.link_span = span.clone();
        let color: Hsla = cx.palette().accent;
        let marks = span
            .map(|range| {
                vec![Mark {
                    range,
                    style: MarkStyle {
                        underline: Some(Underline {
                            color,
                            wavy: false,
                            thickness: gpui::px(1.),
                        }),
                        ..MarkStyle::default()
                    },
                }]
            })
            .unwrap_or_default();
        self.lattice
            .update(cx, |lattice, cx| lattice.set_marks(LINK_LAYER, marks, cx));
    }

    /// Whether `at` is over a margin review card, pip or popover, drawn over
    /// the source without blocking the pointer (the composer, the selection
    /// toolbar and the outline rail block it).
    fn over_margin_review(&self, at: gpui::Point<gpui::Pixels>) -> bool {
        self.margin.layout.is_some()
            && self
                .margin
                .painted
                .borrow()
                .iter()
                .any(|(_, bounds)| bounds.contains(&at))
    }

    /// A right-click outside the selection puts the caret under the pointer,
    /// at the line's end past it.
    fn caret_to_pointer(
        &mut self,
        at: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(offset) = self
            .lattice
            .update(cx, |lattice, cx| lattice.caret_offset_at(at, window, cx))
        else {
            return;
        };
        let editor = self.editor().clone();
        editor.update(cx, |editor, cx| {
            let snapshot = editor.buffer().read(cx).snapshot(cx);
            let selection = editor.selections.newest_anchor();
            let (start, end) = (
                selection.start.to_offset(&snapshot).0,
                selection.end.to_offset(&snapshot).0,
            );
            if !(start..=end).contains(&offset) {
                editor.change_selections(SelectionEffects::no_scroll(), window, cx, |selections| {
                    selections.select_ranges([MultiBufferOffset(offset)..MultiBufferOffset(offset)])
                });
            }
        });
        let focus = self.editor().focus_handle(cx);
        window.focus(&focus, cx);
    }

    /// The spelling items for a right-click at `at`: the misspelling there
    /// and the checker's guesses, asked once as the menu opens.
    fn spelling_menu_at(
        &self,
        at: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<SpellingMenu> {
        let spelling = self.spelling.clone()?;
        let offset = self
            .lattice
            .update(cx, |lattice, cx| lattice.character_at(at, window, cx))?;
        let misspelling = spelling.read(cx).misspelling_at(offset, cx)?;
        let mut guesses = spelling.read(cx).guesses(&misspelling.word);
        guesses.truncate(MAX_GUESSES);
        Some(SpellingMenu {
            spelling,
            misspelling,
            guesses,
        })
    }
}

/// As many guesses as a macOS text view's menu lists.
const MAX_GUESSES: usize = 6;

/// What the right-click menu offers on a misspelled word.
#[derive(Clone)]
pub(super) struct SpellingMenu {
    spelling: gpui::Entity<lattice_editor::spelling::Spelling>,
    misspelling: Misspelling,
    guesses: Vec<String>,
}

impl SpellingMenu {
    fn items(&self, mut menu: Menu) -> Menu {
        if self.guesses.is_empty() {
            menu = menu.item(
                MenuAction::new(tc!("macOS menu bar", "No Guesses Found"), |_, _| {})
                    .disabled(true),
            );
        }
        for guess in &self.guesses {
            let (spelling, misspelling, guess) = (
                self.spelling.clone(),
                self.misspelling.clone(),
                guess.clone(),
            );
            menu = menu.item(MenuAction::new(guess.clone(), move |_, cx| {
                spelling.update(cx, |spelling, cx| {
                    spelling.correct(&misspelling, &guess, cx)
                })
            }));
        }
        let (ignore, learn) = (self.spelling.clone(), self.spelling.clone());
        let (ignored, learned) = (self.misspelling.word.clone(), self.misspelling.word.clone());
        menu.separator()
            .item(MenuAction::new(
                tc!("macOS menu bar", "Ignore Spelling"),
                move |_, cx| ignore.update(cx, |spelling, cx| spelling.ignore(&ignored, cx)),
            ))
            .item(MenuAction::new(
                tc!("macOS menu bar", "Learn Spelling"),
                move |_, cx| learn.update(cx, |spelling, cx| spelling.learn(&learned, cx)),
            ))
            .separator()
    }
}
