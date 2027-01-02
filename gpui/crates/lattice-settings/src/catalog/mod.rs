//! The catalog an agent reads and changes settings through: every setting by
//! id, what it accepts and who may change it. An id the file holds is its
//! path in `settings.json` (`appearance.editorFontSize`), which is also the
//! unit `userSet` records, so one table serves reading, writing and taking a
//! change back.
//!
//! [`plan`] is the only way a change gets in, and it is all or nothing: one
//! refused id or value refuses every edit beside it. A setting that decides
//! what a program may run, reach or send is [`Access::User`] and is never
//! written here, only opened in Settings for the writer to change.
//!
//! Every setting of the file is in [`ITEMS`] or in [`EXCLUDED`] with why; a
//! test holds the two to the file's layout.

mod agent;
mod change;

use change::unit;
use serde_json::Value;

use crate::{
    AGENT_FONT_SIZE_RANGE, Accent, AccentPreset, AutoBuildMode, Choice, CitationCommand, CodeTheme,
    CodeThemeVariant, EditorKeymap, FONT_SIZE_RANGE, INTERFACE_SCALE_STEPS, InterfaceLanguage,
    LINE_HEIGHT_RANGE, OPEN_TAB_LIMIT_RANGE, ProseLineWidth, RECENT_PROJECTS_SHOWN_CHOICES,
    Settings, TERMINAL_FONT_SIZE_RANGE, TERMINAL_LINE_HEIGHT_RANGE, TERMINAL_SCROLLBACK_RANGE,
    TabStyle, TerminalCursor, TerminalMode, TerminalScheme, ThemePreference, Tint, ToastPosition,
    Translucency, normalize_font_name, usable_citation_template,
};

pub use agent::{AgentChange, Host, Kept, agent_change, in_interface, request, take_back};
pub use change::{
    FileText, SettingDelta, apply, mark_chosen, restore_keys, restore_text, untouched,
};

/// The value that puts a setting back to its default.
pub const DEFAULT: &str = "default";

/// What a setting accepts.
#[derive(Clone, Copy, Debug)]
pub enum Accepts {
    Switch,
    OneOf(fn() -> Vec<&'static str>),
    /// A number in the range; one the setting would round is refused.
    Range(f64, f64),
    Steps(fn() -> Vec<f64>),
    /// An installed font's name, or "" for the default face.
    Font,
    /// An installed theme's id, or "" for none.
    Theme,
    /// "theme", an accent preset or `#rrggbb`.
    Accent,
    /// A citation template holding `{key}`.
    Template,
}

/// Who may change a setting.
#[derive(Clone, Copy, Debug)]
pub enum Access {
    Agent(Accepts),
    /// Only the writer, in Settings.
    User,
}

#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub id: &'static str,
    pub area: &'static str,
    /// The Settings row that shows it, by the id Settings search reveals.
    pub row: Option<&'static str>,
    pub access: Access,
}

impl Item {
    /// Whether the value is the open project's, not `settings.json`'s.
    pub fn in_project(&self) -> bool {
        self.id.starts_with("project.")
    }
}

const fn agent(id: &'static str, area: &'static str, row: &'static str, accepts: Accepts) -> Item {
    Item {
        id,
        area,
        row: Some(row),
        access: Access::Agent(accepts),
    }
}

const fn user(id: &'static str, area: &'static str, row: &'static str) -> Item {
    Item {
        id,
        area,
        row: Some(row),
        access: Access::User,
    }
}

const fn user_unshown(id: &'static str, area: &'static str) -> Item {
    Item {
        id,
        area,
        row: None,
        access: Access::User,
    }
}

fn tags<T: Choice>() -> Vec<&'static str> {
    T::ALL.iter().map(|choice| choice.tag()).collect()
}

fn engines() -> Vec<&'static str> {
    vec!["pdf", "xelatex", "lualatex"]
}

fn scales() -> Vec<f64> {
    INTERFACE_SCALE_STEPS
        .iter()
        .map(|step| rounded(f64::from(*step)))
        .collect()
}

fn recent_counts() -> Vec<f64> {
    RECENT_PROJECTS_SHOWN_CHOICES
        .iter()
        .map(|count| f64::from(*count))
        .collect()
}

const fn range(min: f32, max: f32) -> Accepts {
    Accepts::Range(min as f64, max as f64)
}

use Accepts::{Font, OneOf, Switch};

pub const ITEMS: &[Item] = &[
    agent(
        "themePreference",
        "appearance",
        "color-theme",
        OneOf(tags::<ThemePreference>),
    ),
    agent(
        "appearance.theme",
        "appearance",
        "theme-palette",
        Accepts::Theme,
    ),
    agent(
        "appearance.tint",
        "appearance",
        "theme-tint",
        OneOf(tags::<Tint>),
    ),
    agent(
        "appearance.accent",
        "appearance",
        "theme-accent",
        Accepts::Accent,
    ),
    agent(
        "appearance.translucency",
        "appearance",
        "translucency",
        OneOf(tags::<Translucency>),
    ),
    agent(
        "appearance.codeTheme",
        "appearance",
        "code-theme",
        OneOf(tags::<CodeTheme>),
    ),
    agent(
        "appearance.codeThemeVariant",
        "appearance",
        "code-theme-variant",
        OneOf(tags::<CodeThemeVariant>),
    ),
    agent(
        "appearance.interfaceLanguage",
        "appearance",
        "interface-language",
        OneOf(tags::<InterfaceLanguage>),
    ),
    agent(
        "appearance.interfaceScale",
        "appearance",
        "interface-size",
        Accepts::Steps(scales),
    ),
    agent("appearance.sourceFont", "appearance", "source-font", Font),
    agent(
        "appearance.editorFontSize",
        "appearance",
        "editor-font-size",
        range(FONT_SIZE_RANGE.0, FONT_SIZE_RANGE.1),
    ),
    agent(
        "appearance.sourceLineHeight",
        "appearance",
        "source-line-height",
        range(LINE_HEIGHT_RANGE.0, LINE_HEIGHT_RANGE.1),
    ),
    agent("appearance.proseFont", "appearance", "prose-font", Font),
    agent(
        "appearance.proseFontSize",
        "appearance",
        "prose-font-size",
        range(FONT_SIZE_RANGE.0, FONT_SIZE_RANGE.1),
    ),
    agent(
        "appearance.proseLineHeight",
        "appearance",
        "prose-line-height",
        range(LINE_HEIGHT_RANGE.0, LINE_HEIGHT_RANGE.1),
    ),
    agent(
        "appearance.proseLineWidth",
        "appearance",
        "prose-line-width",
        OneOf(tags::<ProseLineWidth>),
    ),
    agent(
        "appearance.agentFontSize",
        "appearance",
        "agent-font-size",
        range(AGENT_FONT_SIZE_RANGE.0, AGENT_FONT_SIZE_RANGE.1),
    ),
    agent(
        "appearance.tabStyle",
        "appearance",
        "tab-style",
        OneOf(tags::<TabStyle>),
    ),
    agent(
        "appearance.maxOpenTabs",
        "appearance",
        "open-tabs",
        Accepts::Range(0., OPEN_TAB_LIMIT_RANGE.1 as f64),
    ),
    agent(
        "appearance.recentProjectsShown",
        "appearance",
        "recent-projects-shown",
        Accepts::Steps(recent_counts),
    ),
    agent(
        "appearance.interfaceSounds",
        "appearance",
        "interface-sounds",
        Switch,
    ),
    agent(
        "appearance.toastPosition",
        "appearance",
        "toast-position",
        OneOf(tags::<ToastPosition>),
    ),
    agent(
        "appearance.editorKeymap",
        "editor",
        "editor-keymap",
        OneOf(tags::<EditorKeymap>),
    ),
    agent(
        "appearance.editorSpellcheck",
        "editor",
        "spellcheck",
        Switch,
    ),
    agent(
        "appearance.latexCompleteOnTyping",
        "editor",
        "latex-complete-on-typing",
        Switch,
    ),
    agent(
        "appearance.pythonCodeHelp",
        "editor",
        "python-code-help",
        Switch,
    ),
    agent("appearance.ruffHints", "editor", "ruff-hints", Switch),
    agent(
        "appearance.smartTypography",
        "editor",
        "smart-typography",
        Switch,
    ),
    agent(
        "appearance.typewriterMode",
        "editor",
        "typewriter-mode",
        Switch,
    ),
    agent(
        "citationCommand",
        "editor",
        "citation-command",
        OneOf(tags::<CitationCommand>),
    ),
    agent(
        "citationTemplate",
        "editor",
        "citation-command",
        Accepts::Template,
    ),
    agent("markAgentChanges", "editor", "mark-agent-changes", Switch),
    agent("saveFullText", "editor", "literature-full-text", Switch),
    agent(
        "autoBuildMode",
        "builds",
        "auto-build",
        OneOf(tags::<AutoBuildMode>),
    ),
    agent("hiddenBuildFiles", "builds", "hidden-build-files", Switch),
    agent("project.engine", "builds", "compile-engine", OneOf(engines)),
    agent(
        "project.stopOnFirstError",
        "builds",
        "stop-on-first-error",
        Switch,
    ),
    user("project.shellEscape", "builds", "shell-escape"),
    agent(
        "terminal.scheme",
        "terminal",
        "terminal-scheme",
        OneOf(tags::<TerminalScheme>),
    ),
    agent(
        "terminal.mode",
        "terminal",
        "terminal-mode",
        OneOf(tags::<TerminalMode>),
    ),
    agent(
        "terminal.higherContrast",
        "terminal",
        "terminal-contrast",
        Switch,
    ),
    agent("terminal.fontFamily", "terminal", "terminal-font", Font),
    agent(
        "terminal.fontSize",
        "terminal",
        "terminal-font-size",
        range(TERMINAL_FONT_SIZE_RANGE.0, TERMINAL_FONT_SIZE_RANGE.1),
    ),
    agent(
        "terminal.lineHeight",
        "terminal",
        "terminal-line-height",
        range(TERMINAL_LINE_HEIGHT_RANGE.0, TERMINAL_LINE_HEIGHT_RANGE.1),
    ),
    agent(
        "terminal.ligatures",
        "terminal",
        "terminal-ligatures",
        Switch,
    ),
    agent(
        "terminal.cursor",
        "terminal",
        "terminal-cursor",
        OneOf(tags::<TerminalCursor>),
    ),
    agent(
        "terminal.cursorBlink",
        "terminal",
        "terminal-cursor-blink",
        Switch,
    ),
    agent(
        "terminal.scrollback",
        "terminal",
        "terminal-scrollback",
        Accepts::Range(
            TERMINAL_SCROLLBACK_RANGE.0 as f64,
            TERMINAL_SCROLLBACK_RANGE.1 as f64,
        ),
    ),
    agent(
        "terminal.copyOnSelect",
        "terminal",
        "terminal-copy-on-select",
        Switch,
    ),
    agent(
        "terminal.optionAsMeta",
        "terminal",
        "terminal-option-meta",
        Switch,
    ),
    user("terminal.shell", "terminal", "terminal-shell"),
    user("terminal.shellCustom", "terminal", "terminal-shell"),
    user("terminal.shellArgs", "terminal", "terminal-shell"),
    user("terminal.loginShell", "terminal", "terminal-login"),
    user("terminal.startIn", "terminal", "terminal-start"),
    user("terminal.startFolder", "terminal", "terminal-start"),
    user("mcpHost", "agent", "mcp-host"),
    user("mcpAgents", "agent", "mcp-agents"),
    user_unshown("agentPanelConsent", "agent"),
    user("agentFolder", "agent", "agent-folder"),
    user("agentReadFolders", "agent", "agent-read-folders"),
    user("modelEndpoint", "agent", "model-endpoint-address"),
    user("modelEndpointKey", "agent", "model-endpoint-key"),
    user("environment", "agent", "agent-restart"),
    user("overleafAccount", "integrations", "overleaf-connection"),
    user("overleafGitToken", "integrations", "overleaf-git-token"),
    user("overleafSyncVia", "integrations", "overleaf-sync-via"),
    user("overleafSyncMode", "integrations", "overleaf-sync-mode"),
    user(
        "overleafRemoteDelete",
        "integrations",
        "overleaf-remote-delete",
    ),
    user("literatureKeys", "integrations", "literature-openalex"),
    user("literatureEmail", "integrations", "literature-email"),
    user("pluginGrants", "integrations", "plugins-install-url"),
    user_unshown("runCommands", "app"),
    user_unshown("pythonEnvironments", "app"),
    user("linkDestination", "app", "link-destination"),
    user("appUpdates", "app", "app-updates"),
    user("pauseUpdates", "app", "pause-updates"),
];

/// The settings the file holds that no agent reads or changes here, and why.
pub const EXCLUDED: &[(&str, &str)] = &[
    ("version", "the file's layout"),
    ("defaults", "the file's defaults generation"),
    (
        "appearance.hiddenTitlebarTools",
        "changed as places of the interface map",
    ),
    (
        "appearance.draftMinutes",
        "the length last picked for Timed drafting",
    ),
    (
        "authorName",
        "the name that signs the writer's own comments",
    ),
    ("settingsTab", "the page Settings was left on"),
    ("latexView", "the view last picked in a file's strip"),
    ("markdownView", "the view last picked in a file's strip"),
    ("bibView", "the view last picked in a file's strip"),
    (
        "livePreview",
        "a per-project choice made beside its download",
    ),
    (
        "livePreviewRemoved",
        "records that the live preview's download was removed",
    ),
    ("buildOutputDocked", "where the build output was last put"),
    ("historyDiffWrap", "a view switch inside History"),
    (
        "terminal.agentOfferOff",
        "which terminal offers the writer dismissed",
    ),
];

pub fn item(id: &str) -> Option<&'static Item> {
    ITEMS.iter().find(|item| item.id == id)
}

/// The areas, in the order the items are listed.
pub fn areas() -> Vec<&'static str> {
    let mut areas: Vec<&'static str> = Vec::new();
    for item in ITEMS {
        if !areas.contains(&item.area) {
            areas.push(item.area);
        }
    }
    areas
}

/// What only the app knows: the fonts and themes installed.
#[derive(Default)]
pub struct Installed {
    pub fonts: Vec<String>,
    pub themes: Vec<String>,
}

/// A number as it is shown and compared: an `f32`'s 1.2, not
/// 1.2000000476837158.
fn rounded(number: f64) -> f64 {
    (number * 10_000.).round() / 10_000.
}

/// A value as a sentence writes it: a number as Settings shows it, 1.6 and
/// 14 rather than 1.600000023841858 and 14.0.
pub fn written(value: &Value) -> String {
    match value.as_f64() {
        // `f64`'s own form drops the `.0` a JSON number keeps.
        Some(number) => rounded(number).to_string(),
        None => value.to_string(),
    }
}

/// Equal, numbers to within what an `f32` read back from JSON may differ.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, a)| b.get(key).is_some_and(|b| same(a, b)))
        }
        _ => match (a.as_f64(), b.as_f64()) {
            (Some(a), Some(b)) => (a - b).abs() < 1e-3,
            _ => a == b,
        },
    }
}

fn pointer(id: &str) -> String {
    format!("/{}", id.replace('.', "/"))
}

/// The value at `id` in a settings file's layout.
fn at(file: &Value, id: &str) -> Value {
    file.pointer(&pointer(id)).cloned().unwrap_or(Value::Null)
}

fn put(file: &mut Value, id: &str, value: Value) {
    match id.split_once('.') {
        Some((unit, name)) => file[unit][name] = value,
        None => file[id] = value,
    }
}

/// The value of `id` in `settings`, as an agent reads it.
pub fn value(settings: &Settings, id: &str) -> Value {
    let value = at(&settings.to_value(), id);
    match value.as_f64() {
        Some(number) if value.is_f64() => rounded(number).into(),
        _ => value,
    }
}

/// `value` if the setting takes it as it is, else why not.
pub fn check(accepts: Accepts, value: &Value, installed: &Installed) -> Result<(), String> {
    let text = value.as_str();
    let fits = match accepts {
        Accepts::Switch => value.is_boolean(),
        Accepts::OneOf(tags) => text.is_some_and(|text| tags().contains(&text)),
        // As they are shown: an `f32`'s 1.2 is over 1.2, and its 2.4 over 2.4.
        Accepts::Range(min, max) => value
            .as_f64()
            .is_some_and(|n| (rounded(min)..=rounded(max)).contains(&rounded(n))),
        Accepts::Steps(steps) => value
            .as_f64()
            .is_some_and(|n| steps().iter().any(|step| (step - n).abs() < 1e-3)),
        Accepts::Font => text
            .is_some_and(|name| name.is_empty() || installed.fonts.iter().any(|font| font == name)),
        Accepts::Theme => {
            text.is_some_and(|id| id.is_empty() || installed.themes.iter().any(|theme| theme == id))
        }
        Accepts::Accent => text.and_then(Accent::parse).is_some(),
        // Empty is the default: the citation command's own form.
        Accepts::Template => {
            text.is_some_and(|text| text.is_empty() || usable_citation_template(text))
        }
    };
    if fits {
        Ok(())
    } else {
        Err(format!("takes {}", describe(accepts, installed)))
    }
}

/// What a setting accepts, in words.
pub fn describe(accepts: Accepts, installed: &Installed) -> String {
    match accepts {
        Accepts::Switch => "true or false".into(),
        Accepts::OneOf(tags) => tags().join(" | "),
        Accepts::Range(min, max) => format!("{}..{}", rounded(min), rounded(max)),
        Accepts::Steps(steps) => steps()
            .iter()
            .map(f64::to_string)
            .collect::<Vec<_>>()
            .join(" | "),
        Accepts::Font => "an installed font's name, or \"\" for the default".into(),
        Accepts::Theme => std::iter::once("\"\"")
            .chain(installed.themes.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" | "),
        Accepts::Accent => format!("theme | {} | #rrggbb", tags::<AccentPreset>().join(" | ")),
        Accepts::Template => "a citation template holding {key}, or \"\" for none".into(),
    }
}

/// A set of edits that may all be made.
#[derive(Debug, PartialEq)]
pub struct Plan {
    /// `settings.json`'s, after.
    pub settings: Settings,
    /// The ids of `settings` that differ from before.
    pub changed: Vec<&'static str>,
    /// The open project's, which the app writes to its manifest.
    pub project: Vec<(&'static str, Value)>,
}

/// Make every edit on a copy of `current`, or refuse them all, saying why
/// for each one refused. `"default"` is the setting's default; `null` for a
/// project setting's.
pub fn plan(
    current: &Settings,
    edits: &[(String, Value)],
    installed: &Installed,
) -> Result<Plan, String> {
    let defaults = Settings::default().to_value();
    let mut file = current.to_value();
    let mut project = Vec::new();
    let mut named = Vec::new();
    let mut refused = Vec::new();
    for (id, asked) in edits {
        let Some(item) = item(id) else {
            refused.push(format!("{id}: no such setting; app_map lists them"));
            continue;
        };
        let Access::Agent(accepts) = item.access else {
            refused.push(format!(
                "{id}: only the user changes it; app_change {{\"open\": \"{id}\"}} shows them where"
            ));
            continue;
        };
        let default = asked.as_str() == Some(DEFAULT);
        if item.in_project() {
            let value = match (default, item.id) {
                (true, "project.engine") => Value::from("pdf"),
                (true, _) => Value::from(false),
                (false, _) => asked.clone(),
            };
            match check(accepts, &value, installed) {
                Ok(()) => project.push((item.id, value)),
                Err(reason) => refused.push(format!("{id}: {reason}")),
            }
            continue;
        }
        let value = if default {
            at(&defaults, item.id)
        } else {
            if let Err(reason) = check(accepts, asked, installed) {
                refused.push(format!("{id}: {reason}"));
                continue;
            }
            asked.clone()
        };
        put(&mut file, item.id, value.clone());
        named.push((item.id, value));
    }
    if !refused.is_empty() {
        return Err(format!("Nothing was changed. {}.", refused.join(". ")));
    }
    // Read back as the file would be: a value it rounds or drops is refused
    // rather than changed into another.
    let settings = Settings::from_value(&file);
    let read = settings.to_value();
    for (id, value) in &named {
        let kept = match *id {
            // Stored with quotes and control characters dropped.
            "appearance.sourceFont" | "appearance.proseFont" | "terminal.fontFamily" => {
                Value::from(normalize_font_name(Some(value)))
            }
            // A preset or color is stored in its canonical spelling.
            "appearance.accent" => at(&read, id),
            _ => value.clone(),
        };
        if !same(&at(&read, id), &kept) {
            refused.push(format!("{id}: {value} cannot be stored as it is"));
        }
    }
    if !refused.is_empty() {
        return Err(format!("Nothing was changed. {}.", refused.join(". ")));
    }
    let before = current.to_value();
    let changed = named
        .iter()
        .map(|(id, _)| *id)
        .filter(|id| at(&before, id) != at(&read, id))
        .collect();
    Ok(Plan {
        settings,
        changed,
        project,
    })
}

#[cfg(test)]
mod host_tests;
#[cfg(test)]
mod tests;
