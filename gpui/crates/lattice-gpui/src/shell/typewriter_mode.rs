//! Typewriter mode (Settings › Editor & builds): the palette's row turning
//! it on or off. The visual Markdown editor keeps the caret's line in the
//! middle of its pane while it is on (`typewriter.ts`), taking the setting
//! from its editor type (`structured/editor_type.rs`).

use gpui::{InteractiveElement as _, actions};
use lattice_i18n::t;

use super::{
    Shell,
    commands::{Command, CommandContext, Section},
    parts::Part,
};

actions!(lattice, [ToggleTypewriterMode]);

fn commands(context: &CommandContext, out: &mut Vec<Command>) {
    out.push(
        Command::new(
            "typewriter-mode",
            if context.typewriter {
                t!("Turn off typewriter mode")
            } else {
                t!("Turn on typewriter mode")
            },
            Section::View,
            ToggleTypewriterMode,
        )
        .keywords(t!("Centre the caret line while writing")),
    );
}

pub(super) const PART: Part = Part {
    install: |_, _| Box::new(()),
    views: &[],
    actions: |element, cx| {
        element.on_action(
            cx.listener(|_: &mut Shell, _: &ToggleTypewriterMode, _, cx| {
                crate::settings::update_appearance(cx, |a| a.typewriter_mode = !a.typewriter_mode)
            }),
        )
    },
    commands,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_row_says_what_it_will_do() {
        let label = |typewriter| {
            let mut out = Vec::new();
            commands(
                &CommandContext {
                    typewriter,
                    ..CommandContext::default()
                },
                &mut out,
            );
            out.remove(0).label
        };
        assert_eq!(label(false).as_ref(), "Turn on typewriter mode");
        assert_eq!(label(true).as_ref(), "Turn off typewriter mode");
    }
}
