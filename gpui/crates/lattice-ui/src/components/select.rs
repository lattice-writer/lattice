//! Select: a field that opens a list of options.
//!
//! Paper's Fields and selection board: the trigger is a field (32px, 28
//! compact, the 6px corner, 12px in, the chosen value and a 12px chevron);
//! the popup is the menu surface on the popover level, 4px below and at
//! least as wide as the trigger. The highlight is the accent wash; the
//! chosen value carries a check. Like a field, the trigger answers with its
//! border, never a ring: hover, keyboard focus and an open list deepen it.
//!
//! GPUI Kit's headless select (`gpui_kit::base::Select`) owns the combobox
//! semantics and the keys that open, confirm and dismiss it (Space, Enter,
//! the arrows, Escape), and moves focus into the list and back. The list
//! moves its highlight with the arrows, Home and End, and the pointer moves
//! the same highlight, so only one option is ever lit: the menu's fluid
//! hover, one fill gliding between options (`crate::fluid_hover`). A long
//! list scrolls inside its 320px cap under Lattice's scrollbar, and the keys
//! keep the highlighted option in view.
//!
//! A [`searchable`](Select::searchable) select, for a list too long to read
//! through, heads the list with a search field that holds the keyboard: it
//! keeps the options whose labels or search terms contain what is typed (an
//! input method's composition waits until it is committed), the arrows and
//! Enter work from the field, and only the rows on screen are built.

use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext as _, Bounds, ClickEvent, ElementId, Entity, FocusHandle,
    Focusable as _, InteractiveElement as _, IntoElement, KeyDownEvent, ListSizingBehavior,
    MouseButton, ParentElement as _, Pixels, RenderOnce, ScrollHandle, ScrollStrategy,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription,
    UniformListScrollHandle, Window, anchored, deferred, div, point, prelude::FluentBuilder as _,
    px, uniform_list,
};
use gpui_kit::base::{
    ElementExt as _, POPUP_PRIORITY, Select as BaseSelect, Selectable,
    actions::{Confirm, SelectDown, SelectUp},
};
use gpui_kit::component::input::{InputEvent, InputState};

use crate::{
    ActiveLattice as _, Icon, TextRole, TextRoleStyle as _,
    components::{
        Field, MENU_INSET, MenuItem, MenuSurface, PopFrom, Step, field::field_height,
        menu::MENU_OFFSET, pop_in, pop_out, step_highlight,
    },
    fluid_hover::FluidHover,
    icons::ICON_SMALL,
    interaction::{mix, track_pointer, use_interaction},
    motion::Exit,
    scrollbar::FluidScrollbar,
    shape,
    tokens::{FONT_WEIGHT_REGULAR, OPACITY_FIELD_DISABLED},
};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type ChangeHandler = Rc<dyn Fn(&usize, &mut Window, &mut App)>;

/// The tallest the list stands before it scrolls.
const LIST_MAX_HEIGHT: Pixels = px(320.);
/// A searchable list is at least this wide: its names run longer than its
/// trigger.
const SEARCH_LIST_MIN_WIDTH: Pixels = px(260.);

/// A select's trigger: the field with its chosen value and a chevron.
///
/// [`Select`] draws one; it is public for a host that opens its own popup.
#[derive(IntoElement)]
pub struct SelectTrigger {
    id: ElementId,
    value: SharedString,
    compact: bool,
    open: bool,
    focused: bool,
    invalid: bool,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

impl SelectTrigger {
    pub fn new(id: impl Into<ElementId>, value: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            value: value.into(),
            compact: false,
            open: false,
            focused: false,
            invalid: false,
            disabled: false,
            on_click: None,
        }
    }

    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    /// While the list is open the edge stays deepened.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Keyboard focus deepens the edge too: a field draws no ring.
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl Selectable for SelectTrigger {
    fn selected(self, selected: bool) -> Self {
        self.open(selected)
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for SelectTrigger {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette().clone();
        let (interaction, pointer) = use_interaction(self.id.clone(), window, cx);
        let deepened = !self.disabled && (self.open || self.focused);
        let border = if self.invalid {
            palette.danger
        } else {
            mix(
                palette.field_border,
                palette.field_border_hover,
                interaction.hover.max(if deepened { 1. } else { 0. }),
            )
        };
        let role = if self.compact {
            TextRole::BodyCompact
        } else {
            TextRole::Body
        };
        let disabled = self.disabled;
        let frame = div().id(self.id);
        let frame = if disabled {
            frame
        } else {
            track_pointer(frame, pointer)
        };
        frame
            .flex()
            .items_center()
            .gap(px(6.))
            .h(field_height(self.compact))
            .pl(px(12.))
            .pr(px(10.))
            .rounded(px(6.))
            .border_1()
            .border_color(border)
            .bg(palette.input)
            .when(disabled, |this| this.opacity(OPACITY_FIELD_DISABLED))
            .when(!disabled, |this| this.cursor_pointer())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_role(role, cx)
                    .font_weight(FONT_WEIGHT_REGULAR)
                    .text_color(palette.text)
                    .child(self.value),
            )
            .child(Icon::CHEVRON_DOWN.element(ICON_SMALL, palette.text_secondary))
            .when_some(self.on_click.filter(|_| !disabled), |this, on_click| {
                this.on_click(move |event, window, cx| on_click(event, window, cx))
            })
    }
}

/// What a select keeps between frames.
struct SelectMemory {
    open: bool,
    highlighted: Option<usize>,
    trigger: FocusHandle,
    list: FocusHandle,
    /// The trigger's bounds as last laid out: the list opens under them, at
    /// least as wide.
    bounds: Bounds<Pixels>,
    /// The list's scroll, which follows the highlight.
    scroll: ScrollHandle,
    /// A searchable list's field and scroll.
    search: Option<Search>,
    /// What the field held at its last change. Text still being composed
    /// is in the field but raises no change, so it filters nothing.
    query: SharedString,
    /// When the list last closed: it plays its exit until the pop tier's
    /// exit has run (`popup-motion.css`).
    closed: Option<std::time::Instant>,
}

#[derive(Clone)]
struct Search {
    input: Entity<InputState>,
    scroll: UniformListScrollHandle,
    _typing: Rc<Subscription>,
}

impl SelectMemory {
    /// Light the row at `ix` of the rows listed, scrolled into view.
    fn highlight(&mut self, ix: Option<usize>) {
        self.highlighted = ix;
        if let Some(ix) = ix {
            match &self.search {
                Some(search) => search.scroll.scroll_to_item(ix, ScrollStrategy::Nearest),
                None => self.scroll.scroll_to_item(ix),
            }
        }
    }
}

/// The options listed, by index: with nothing typed, those before
/// `search_only_from` and the chosen one; else every one whose label or
/// search terms hold what is typed, in any case.
fn listed(
    options: &[SharedString],
    terms: &[SharedString],
    query: &str,
    selected: Option<usize>,
    search_only_from: usize,
) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    (0..options.len())
        .filter(|&ix| {
            if query.is_empty() {
                ix < search_only_from || selected == Some(ix)
            } else {
                options[ix].to_lowercase().contains(&query)
                    || terms
                        .get(ix)
                        .is_some_and(|term| term.to_lowercase().contains(&query))
            }
        })
        .collect()
}

/// A select: a trigger and its list of options.
#[derive(IntoElement)]
pub struct Select {
    id: ElementId,
    options: Vec<SharedString>,
    selected: Option<usize>,
    placeholder: SharedString,
    compact: bool,
    invalid: bool,
    disabled: bool,
    default_open: bool,
    /// The search field's placeholder and the words for no match.
    search: Option<(SharedString, SharedString)>,
    search_only_from: usize,
    search_terms: Vec<SharedString>,
    on_change: Option<ChangeHandler>,
}

impl Select {
    pub fn new(
        id: impl Into<ElementId>,
        options: impl IntoIterator<Item = impl Into<SharedString>>,
        selected: Option<usize>,
    ) -> Self {
        Self {
            id: id.into(),
            options: options.into_iter().map(Into::into).collect(),
            selected,
            placeholder: SharedString::default(),
            compact: false,
            invalid: false,
            disabled: false,
            default_open: false,
            search: None,
            search_only_from: usize::MAX,
            search_terms: Vec::new(),
            on_change: None,
        }
    }

    /// Shown in the trigger while nothing is chosen.
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Open on the first frame (the gallery shows the list at rest).
    pub fn default_open(mut self, open: bool) -> Self {
        self.default_open = open;
        self
    }

    /// Head the list with a search field; `none` is said when nothing
    /// matches what is typed.
    pub fn searchable(
        mut self,
        placeholder: impl Into<SharedString>,
        none: impl Into<SharedString>,
    ) -> Self {
        self.search = Some((placeholder.into(), none.into()));
        self
    }

    /// List the options from `ix` on only for a search (the chosen one is
    /// always listed).
    pub fn search_only_from(mut self, ix: usize) -> Self {
        self.search_only_from = ix;
        self
    }

    /// More text a search finds each option by, in the options' order.
    pub fn search_terms(mut self, terms: Vec<SharedString>) -> Self {
        self.search_terms = terms;
        self
    }

    /// Called with the chosen option's index.
    pub fn on_change(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let child = |name: &'static str| {
            ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), name.into())
        };
        let (default_open, selected) = (self.default_open, self.selected);
        let search_placeholder = self
            .search
            .as_ref()
            .map(|(placeholder, _)| placeholder.clone());
        let memory = window.use_keyed_state(child("memory"), cx, move |window, cx| {
            let search = search_placeholder.map(|placeholder| {
                let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
                // Typing lights the first match.
                let typing = cx.subscribe(&input, |m: &mut SelectMemory, input, event, cx| {
                    if let InputEvent::Change = event {
                        m.query = input.read(cx).value();
                        m.highlight(Some(0));
                        cx.notify();
                    }
                });
                Search {
                    input,
                    scroll: UniformListScrollHandle::new(),
                    _typing: Rc::new(typing),
                }
            });
            SelectMemory {
                open: default_open,
                highlighted: selected,
                trigger: cx.focus_handle(),
                list: cx.focus_handle(),
                bounds: Bounds::default(),
                scroll: ScrollHandle::new(),
                search,
                query: SharedString::default(),
                closed: None,
            }
        });
        let reduce = cx.reduce_motion();
        let (open, highlighted, trigger_focus, list_focus, bounds, scroll, closed, search) = {
            let m = memory.read(cx);
            (
                m.open && !self.disabled,
                m.highlighted,
                m.trigger.clone(),
                m.list.clone(),
                m.bounds,
                m.scroll.clone(),
                m.closed,
                m.search.clone(),
            )
        };
        // The list just closed: its picture leaves as a popup does.
        let leaving = (!open)
            .then_some(closed)
            .flatten()
            .map(|closed| closed.elapsed())
            .filter(|elapsed| !Exit::POPUP.is_done(*elapsed));
        if leaving.is_some() {
            window.request_animation_frame();
        }
        let value = self
            .selected
            .and_then(|ix| self.options.get(ix).cloned())
            .unwrap_or_else(|| self.placeholder.clone());
        let query = memory.read(cx).query.clone();
        let shown = Rc::new(listed(
            &self.options,
            &self.search_terms,
            &query,
            selected,
            self.search_only_from,
        ));
        let count = shown.len();
        // Where the chosen option stands with nothing typed, as the list opens.
        let chosen_row = selected.and_then(|selected| {
            listed(
                &self.options,
                &[],
                "",
                Some(selected),
                self.search_only_from,
            )
            .iter()
            .position(|&ix| ix == selected)
        });
        // The keys go to the search field where there is one.
        let list_focus = search
            .as_ref()
            .map_or(list_focus, |search| search.input.focus_handle(cx));
        let on_change = self.on_change.clone();

        // Opening lights the chosen option; closing hands focus back to the
        // trigger (the headless select does it for Escape and Enter).
        let set_open = {
            let memory = memory.clone();
            let search = search.clone();
            Rc::new(move |open: bool, window: &mut Window, cx: &mut App| {
                // A list opens on the whole of it, whatever was last typed.
                if let Some(search) = search.as_ref().filter(|_| open) {
                    search
                        .input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                }
                memory.update(cx, |m, cx| {
                    if open {
                        m.query = SharedString::default();
                    }
                    if m.open && !open && !reduce {
                        m.closed = Some(std::time::Instant::now());
                    }
                    m.open = open;
                    m.highlight(chosen_row);
                    cx.notify();
                })
            })
        };
        let commit = {
            let memory = memory.clone();
            let on_change = on_change.clone();
            let set_open = set_open.clone();
            Rc::new(
                move |ix: Option<usize>, window: &mut Window, cx: &mut App| {
                    let trigger = memory.read(cx).trigger.clone();
                    set_open(false, window, cx);
                    trigger.focus(window, cx);
                    if let (Some(ix), Some(on_change)) = (ix, on_change.as_ref()) {
                        on_change(&ix, window, cx);
                    }
                },
            )
        };

        let keyboard_focus = trigger_focus.is_focused(window) && window.last_input_was_keyboard();
        let trigger = SelectTrigger::new(child("trigger"), value)
            .open(open)
            .focused(keyboard_focus)
            .invalid(self.invalid)
            .disabled(self.disabled)
            .when(self.compact, SelectTrigger::compact);

        let list = ((open || leaving.is_some()) && bounds.size.width > px(0.)).then(|| {
            // One fill for the pointer and the keys (the app's select runs
            // the menu's fluid hover), opening on the chosen option.
            let hover = FluidHover::new(child("fluid"), window, cx)
                .fill(cx.palette().accent_soft)
                .radius(shape::MENU.inner())
                .follow(highlighted, cx);
            let row = {
                let select = std::sync::Arc::new(self.id.clone());
                let options = Rc::new(self.options.clone());
                let shown = shown.clone();
                let hover = hover.clone();
                let choose = commit.clone();
                Rc::new(move |at: usize, cx: &App| -> AnyElement {
                    let ix = shown[at];
                    let choose = choose.clone();
                    let row = MenuItem::new(
                        ElementId::NamedChild(
                            select.clone(),
                            SharedString::from(format!("option-{ix}")),
                        ),
                        options[ix].clone(),
                    )
                    .checked(selected == Some(ix))
                    .highlighted(hover.lit(cx) == Some(at))
                    .fluid()
                    .on_click(move |_, window, cx| choose(Some(ix), window, cx));
                    hover.item(at, row).into_any_element()
                })
            };
            let lit = hover.clone();
            // The keys go on from the option the pointer lit.
            let mover = |step: Step| {
                let memory = memory.clone();
                let lit = lit.clone();
                move |cx: &mut App| {
                    let next = step_highlight(&vec![true; count], lit.lit(cx), step);
                    lit.key_to(next, cx);
                    memory.update(cx, |m, cx| {
                        m.highlight(next);
                        cx.notify();
                    })
                }
            };
            let (up, down, home, end) = (
                mover(Step::Previous),
                mover(Step::Next),
                mover(Step::First),
                mover(Step::Last),
            );
            let fill = hover.highlight();
            let close = commit.clone();
            let confirm = commit.clone();
            let picked = shown.clone();
            let searching = search.is_some();
            // Enter and Space confirm here, in the list, rather than at the
            // headless root: after its own confirm the root hands focus back
            // to the list, which has closed by then.
            let surface = div()
                .id(child("list"))
                .when(!searching, |list| list.track_focus(&list_focus))
                .on_action(move |_: &SelectUp, _, cx| up(cx))
                .on_action(move |_: &SelectDown, _, cx| down(cx))
                .on_action(move |_: &Confirm, window, cx| {
                    // Nothing lit after typing: Enter takes the row the
                    // keys stand on, the first match.
                    let ix = hover
                        .lit(cx)
                        .or(highlighted.filter(|_| searching))
                        .and_then(|at| picked.get(at).copied());
                    confirm(ix, window, cx)
                })
                .on_key_down(move |event: &KeyDownEvent, _, cx| {
                    match event.keystroke.key.as_str() {
                        // In a search field these move the caret.
                        _ if searching => return,
                        "home" => home(cx),
                        "end" => end(cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                })
                // The open list takes the pointer from what it covers: a press
                // on an option would otherwise also land on whatever lies
                // under it, a theme tile or the scrim that closes Settings
                // (lattice#1489). Leaving, it takes no input.
                .when(leaving.is_none(), |list| {
                    list.occlude()
                        .on_mouse_down_out(move |_, window, cx| close(None, window, cx))
                })
                .child({
                    let menu = MenuSurface::new()
                        .min_w(bounds.size.width)
                        .max_h(LIST_MAX_HEIGHT);
                    match (&search, &self.search) {
                        (Some(search), Some((_, none))) => menu
                            .w(bounds.size.width.max(SEARCH_LIST_MIN_WIDTH))
                            .max_h(LIST_MAX_HEIGHT + field_height(true))
                            .child(
                                div()
                                    .pb(MENU_INSET)
                                    .child(Field::new(&search.input).search().compact()),
                            )
                            .child({
                                // As tall as the matches, up to the cap.
                                let rows = div()
                                    .relative()
                                    // One line a row, as the list counts on.
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(fill);
                                if count == 0 {
                                    rows.child(
                                        div()
                                            .px(px(10.))
                                            .py(px(6.))
                                            .text_color(cx.palette().text_secondary)
                                            .child(none.clone()),
                                    )
                                } else {
                                    let row = row.clone();
                                    let handle = search.scroll.0.borrow().base_handle.clone();
                                    rows.child(
                                        uniform_list(child("rows"), count, move |range, _, cx| {
                                            range.map(|at| row(at, cx)).collect()
                                        })
                                        .track_scroll(&search.scroll)
                                        .with_sizing_behavior(ListSizingBehavior::Infer)
                                        .w_full()
                                        .max_h(LIST_MAX_HEIGHT - MENU_INSET * 2.),
                                    )
                                    .child(FluidScrollbar::vertical(child("bar"), &handle))
                                }
                            }),
                        _ => menu.child(
                            // The fill and the bar are laid over the rows'
                            // viewport, which clips them.
                            div()
                                .relative()
                                .child(fill)
                                .child(
                                    div()
                                        .id(child("rows"))
                                        .flex()
                                        .flex_col()
                                        .max_h(LIST_MAX_HEIGHT - MENU_INSET * 2.)
                                        .overflow_y_scroll()
                                        .track_scroll(&scroll)
                                        .children((0..count).map(|at| row(at, cx))),
                                )
                                .child(FluidScrollbar::vertical(child("bar"), &scroll)),
                        ),
                    }
                });
            deferred(
                anchored()
                    .position(point(bounds.left(), bounds.bottom() + MENU_OFFSET))
                    .snap_to_window_with_margin(px(8.))
                    .child(match leaving {
                        Some(elapsed) => pop_out(PopFrom::Above, elapsed, surface),
                        None => pop_in(child("pop"), PopFrom::Above, surface),
                    }),
            )
            .with_priority(POPUP_PRIORITY)
        });
        // Until the trigger has been laid out once the list has nowhere to
        // stand; one more frame places it.
        if open && list.is_none() {
            window.request_animation_frame();
        }

        let toggle = set_open.clone();
        let list_handle = list_focus.clone();
        BaseSelect::new(child("root"))
            .open(open)
            .disabled(self.disabled)
            .focus_handle(&trigger_focus)
            .content_focus_handle(&list_focus)
            .on_open_change(move |open, window, cx| set_open(open, window, cx))
            .child(
                div()
                    .id(child("anchor"))
                    .relative()
                    .on_prepaint({
                        let memory = memory.clone();
                        move |bounds, _, cx| {
                            if memory.read(cx).bounds != bounds {
                                memory.update(cx, |m, cx| {
                                    m.bounds = bounds;
                                    cx.notify();
                                });
                            }
                        }
                    })
                    // The press toggles. An open list closes on any press
                    // outside it first, so a press on the trigger that finds
                    // it already closed this frame leaves it closed.
                    .when(!self.disabled, |this| {
                        this.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                            let now = memory.read(cx).open;
                            if now == open {
                                toggle(!open, window, cx);
                                if !open {
                                    list_handle.focus(window, cx);
                                }
                            }
                        })
                    })
                    .child(trigger),
            )
            .children(list)
    }
}
