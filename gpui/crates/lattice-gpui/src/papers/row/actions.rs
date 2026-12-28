//! A row's actions: the citation key's copy button, its link, Edit and
//! Remove, as buttons on the row and behind ⋯ (`fit.rs` says which).

use gpui::{
    Anchor, AnyElement, App, ClickEvent, Context, ElementId, Hsla, InteractiveElement as _,
    IntoElement, ParentElement as _, Pixels, RenderOnce, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use gpui_kit::base::Selectable;
use lattice_core::papers::PaperSummary;
use lattice_i18n::t;
use lattice_ui::{
    ActiveLattice as _, Icon,
    components::{LatticeTooltip, MenuAction, MenuPopover},
    icons::ICON,
    interaction::{mix, track_pointer, use_interaction},
};

use super::{
    child_id,
    fit::{self, Act},
    inside_row, probe, tooltip,
};
use crate::papers::{PapersEvent, PapersPanel, model};

const KEY_TEXT: Pixels = px(11.);
/// The key button's inset, gap and icon around its text.
const KEY_CHROME: f32 = 4. + 4. + 11. + 4.;

/// The drawn actions and the width they take of the line.
pub(super) struct Drawn {
    pub elements: Vec<AnyElement>,
    pub width: f32,
}

/// A 24px square control's look: the compact corner, lit in `wash` as far
/// as `lit` says.
fn square(id: ElementId, wash: Hsla, lit: f32) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .relative()
        .flex_none()
        .size(px(fit::ACTION))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .bg(mix(Hsla::transparent_black(), wash, lit))
        .cursor_pointer()
}

/// A row's small action: the secondary ink, lit in the accent wash (the
/// danger wash for Remove) on the fast tier.
fn action(
    id: ElementId,
    icon: Icon,
    label: &'static str,
    danger: bool,
    window: &mut Window,
    cx: &mut App,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let palette = cx.palette().clone();
    let (interaction, pointer) = use_interaction(id.clone(), window, cx);
    let (wash, ink) = if danger {
        (palette.danger_soft, palette.danger)
    } else {
        (palette.accent_soft, palette.accent)
    };
    inside_row(track_pointer(square(id, wash, interaction.hover), pointer))
        .tooltip(tooltip(label))
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            on_click(event, window, cx);
        })
        .child(icon.element(ICON, mix(palette.text_secondary, ink, interaction.hover)))
}

/// Copy's tooltip names the whole key, which the row may cut or leave out.
fn key_tooltip(key: SharedString) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    move |_, cx| LatticeTooltip::view(t!("Copy citation key"), Some(key.clone()), cx)
}

/// ⋯, shown pressed while its menu is open.
#[derive(IntoElement)]
struct More {
    id: ElementId,
    citation_key: String,
    /// The key to show a check for, for the moment after it was copied.
    copied: Option<String>,
    open: bool,
}

impl Selectable for More {
    fn selected(mut self, selected: bool) -> Self {
        self.open = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for More {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette().clone();
        let (interaction, pointer) = use_interaction(self.id.clone(), window, cx);
        let lit = if self.open { 1. } else { interaction.hover };
        let ink = mix(palette.text_secondary, palette.accent, lit);
        let glyph = match self.copied {
            Some(key) if lattice_ui::copy_flash::active(&key, cx) => {
                lattice_ui::copy_flash::mark_icon(&key, ICON, ink, cx).into_any_element()
            }
            _ => Icon::ELLIPSIS.element(ICON, ink).into_any_element(),
        };
        track_pointer(square(self.id, palette.accent_soft, lit), pointer)
            .tooltip(tooltip(t!("More actions")))
            .child(glyph)
            .children(probe(&self.citation_key, "more"))
    }
}

impl PapersPanel {
    fn act_label(act: Act) -> (&'static str, Icon) {
        match act {
            Act::Copy => (t!("Copy citation key"), Icon::COPY),
            Act::Link => (t!("Open link in browser"), Icon::EXTERNAL_LINK),
            Act::Edit => (t!("Edit bibliography entry"), Icon::PENCIL),
            Act::Remove => (t!("Remove from the bibliography"), Icon::TRASH),
        }
    }

    /// What `act` does to `paper`, from a button or from ⋯.
    fn act_runner(
        &self,
        act: Act,
        paper: &PaperSummary,
        cx: &Context<Self>,
    ) -> impl Fn(&mut Window, &mut App) + 'static {
        let view = cx.entity().downgrade();
        let paper = paper.clone();
        let link = model::link_url(&paper);
        move |_, cx| {
            if act == Act::Link {
                if let Some(link) = &link {
                    model::open_link(link, cx);
                }
                return;
            }
            view.update(cx, |this, cx| match act {
                Act::Copy => {
                    if let Some(key) = paper.citation_key.clone() {
                        this.copy(key, cx);
                    }
                }
                Act::Edit => cx.emit(PapersEvent::EditEntry(Box::new(paper.clone()))),
                Act::Remove => this.remove(&paper, cx),
                Act::Link => {}
            })
            .ok();
        }
    }

    /// Draw `actions` for `paper`'s row. `strong` is the open or selected
    /// row's darker ink.
    pub(super) fn row_actions(
        &self,
        paper: &PaperSummary,
        row_id: &ElementId,
        actions: fit::Actions,
        strong: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Drawn {
        let palette = cx.palette().clone();
        let citation_key = paper.citation_key.clone().unwrap_or_default();
        let mut drawn = Drawn {
            elements: Vec::new(),
            width: 0.,
        };
        for act in actions.inline {
            let run = self.act_runner(act, paper, cx);
            let (label, icon) = Self::act_label(act);
            let element = match act {
                Act::Copy => {
                    let id = child_id(row_id, "key");
                    let (interaction, pointer) = use_interaction(id.clone(), window, cx);
                    let copy = if actions.named {
                        let font = cx.lattice().fonts.editor.clone();
                        let rest = if strong {
                            palette.text_secondary
                        } else {
                            palette.line_number
                        };
                        let ink = mix(rest, palette.text, interaction.hover);
                        let run_text = gpui::TextRun {
                            len: citation_key.len(),
                            font: gpui::font(font.clone()),
                            color: ink,
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let text = window.text_system().shape_line(
                            citation_key.clone().into(),
                            KEY_TEXT,
                            &[run_text],
                            None,
                        );
                        let width = (f32::from(text.width()).ceil() + KEY_CHROME).min(fit::KEY_MAX);
                        drawn.width += width;
                        div()
                            .id(id)
                            .relative()
                            .flex_none()
                            .w(px(width))
                            .h(px(fit::ACTION))
                            .px(px(4.))
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .rounded(px(4.))
                            .bg(mix(
                                Hsla::transparent_black(),
                                palette.hover,
                                interaction.hover,
                            ))
                            .cursor_pointer()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(font)
                                    .text_size(KEY_TEXT)
                                    .line_height(px(16.))
                                    .text_color(ink)
                                    .child(citation_key.clone()),
                            )
                            .child(div().flex_none().child(lattice_ui::copy_flash::mark_icon(
                                &citation_key,
                                px(11.),
                                ink,
                                cx,
                            )))
                    } else {
                        drawn.width += fit::ACTION;
                        let ink = mix(palette.text_secondary, palette.accent, interaction.hover);
                        square(id, palette.accent_soft, interaction.hover).child(
                            lattice_ui::copy_flash::mark_icon(&citation_key, ICON, ink, cx),
                        )
                    };
                    inside_row(track_pointer(copy, pointer))
                        .tooltip(key_tooltip(citation_key.clone().into()))
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            run(window, cx);
                        })
                        .children(probe(&citation_key, "copy"))
                }
                _ => {
                    drawn.width += fit::ACTION;
                    let (name, danger) = match act {
                        Act::Link => ("link", false),
                        Act::Edit => ("edit", false),
                        _ => ("remove", true),
                    };
                    action(
                        child_id(row_id, name),
                        icon,
                        label,
                        danger,
                        window,
                        cx,
                        move |_, window, cx| run(window, cx),
                    )
                    .children(probe(&citation_key, name))
                }
            };
            drawn.elements.push(element.into_any_element());
        }
        if !actions.menu.is_empty() {
            drawn.width += fit::ACTION;
            drawn
                .elements
                .push(self.row_menu(paper, row_id, actions.menu, cx));
        }
        drawn
    }

    fn row_menu(
        &self,
        paper: &PaperSummary,
        row_id: &ElementId,
        acts: Vec<Act>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let paper_key = model::paper_key(paper);
        let trigger = More {
            id: child_id(row_id, "more"),
            citation_key: paper.citation_key.clone().unwrap_or_default(),
            copied: paper
                .citation_key
                .clone()
                .filter(|_| acts.contains(&Act::Copy)),
            open: false,
        };
        let items: Vec<_> = acts
            .into_iter()
            .map(|act| {
                let run = std::rc::Rc::new(self.act_runner(act, paper, cx));
                (act, run)
            })
            .collect();
        let view = cx.entity().downgrade();
        MenuPopover::new(child_id(row_id, "menu"), trigger, move |mut menu, _, _| {
            for (act, run) in &items {
                let (label, icon) = Self::act_label(*act);
                let run = run.clone();
                let item = MenuAction::new(label, move |window, cx| run(window, cx)).icon(icon);
                menu = menu.item(if *act == Act::Remove {
                    item.destructive()
                } else {
                    item
                });
            }
            menu
        })
        .anchor(Anchor::TopRight)
        // The row keeps its actions out under its menu, though the pointer
        // has left it for the menu.
        .on_open_change(move |open, _, cx| {
            view.update(cx, |this, cx| {
                this.row_menu = open.then(|| paper_key.clone());
                cx.notify();
            })
            .ok();
        })
        .into_any_element()
    }
}
