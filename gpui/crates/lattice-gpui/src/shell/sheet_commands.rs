//! The commands of the sheet in front, in the palette as the Tauri app lists
//! them (`spreadsheet-commands.ts`): the sheet's page owns the list and runs
//! what is chosen, as its toolbar and menus would (`structured.rs`).

use gpui::{App, Context, Entity, InteractiveElement as _, WeakEntity};

use super::{
    Shell,
    commands::{Command, CommandContext, Section},
    parts::Part,
};
use crate::structured::{StructuredDocument, StructuredKind};

/// Run a command the page in front listed, by its name there.
#[derive(Clone, Debug, PartialEq, Eq, gpui::Action)]
#[action(namespace = lattice, no_json)]
pub struct RunSheetCommand {
    pub run: String,
}

impl Shell {
    /// The spreadsheet that is the document in front, if one is.
    pub(crate) fn front_sheet(&self, cx: &App) -> Option<Entity<StructuredDocument>> {
        let path = self.root(cx)?.join(self.active_document(cx)?);
        let editor = self
            .editors
            .iter()
            .filter_map(WeakEntity::upgrade)
            .find(|editor| editor.read(cx).path() == path)?;
        let document = editor.read(cx).structured()?;
        (document.read(cx).kind() == StructuredKind::Sheet).then(|| document.clone())
    }
}

/// The part's state: it keeps none of its own.
struct SheetCommands;

fn commands(context: &CommandContext, out: &mut Vec<Command>) {
    out.extend(context.sheet_commands.iter().map(|command| {
        Command::new(
            command.id.clone(),
            command.label.clone(),
            Section::Spreadsheet,
            RunSheetCommand {
                run: command.run.clone(),
            },
        )
        .keywords(command.keywords.clone())
    }));
}

pub(super) const PART: Part = Part {
    install: |_, _| Box::new(SheetCommands),
    views: &[],
    actions: |element, cx| {
        element.on_action(cx.listener(
            |this: &mut Shell, action: &RunSheetCommand, window, cx: &mut Context<Shell>| {
                if let Some(sheet) = this.front_sheet(cx) {
                    sheet.update(cx, |sheet, cx| sheet.run_command(&action.run, window, cx));
                }
            },
        ))
    },
    commands,
};
