//! Settings › Terminal: how the terminal draws, which shell it starts and
//! how it behaves. Every default is how the terminal worked before it had a
//! page of its own, so a store that never chose one reads as it always did.

use serde::Serialize;
use serde_json::{Map, Value};

use super::{Choice, choice, js_number};

pub const TERMINAL_FONT_SIZE: f32 = 12.;
pub const TERMINAL_FONT_SIZE_RANGE: (f32, f32) = (10., 24.);
pub const TERMINAL_LINE_HEIGHT: f32 = 1.2;
pub const TERMINAL_LINE_HEIGHT_RANGE: (f32, f32) = (1.0, 2.0);
pub const TERMINAL_SCROLLBACK: u32 = 5000;
pub const TERMINAL_SCROLLBACK_RANGE: (u32, u32) = (100, 100_000);
/// The ratio a program's colour is lifted to when higher contrast is on.
pub const TERMINAL_MINIMUM_CONTRAST: f32 = 4.5;

choice!(
    /// The terminal's colours: the code theme's own (a theme file's terminal
    /// colours still apply), or one of the built-in schemes.
    TerminalScheme {
        FollowCodeTheme = "follow",
        Vscode = "vscode",
        Github = "github",
        One = "one",
        Solarized = "solarized",
        Catppuccin = "catppuccin",
        TokyoNight = "tokyo-night",
        Dracula = "dracula",
        Nord = "nord",
        Monokai = "monokai",
    } default FollowCodeTheme
);
choice!(
    /// Whether the terminal's colours go light or dark with the app.
    TerminalMode { FollowApp = "app", Dark = "dark", Light = "light" } default FollowApp
);
choice!(
    TerminalCursor { Bar = "bar", Block = "block", Underline = "underline" } default Bar
);
choice!(
    /// Where a new terminal starts.
    TerminalStart { Project = "project", Home = "home", Custom = "custom" } default Project
);

/// Everything Settings › Terminal keeps.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalSettings {
    pub scheme: TerminalScheme,
    pub mode: TerminalMode,
    /// A program's colour is lifted to 4.5:1 on its ground (on), or drawn as
    /// it asked (off).
    pub higher_contrast: bool,
    /// A face for the terminal, or "" to follow the source editor's.
    pub font_family: String,
    pub font_size: f32,
    pub line_height: f32,
    pub ligatures: bool,
    pub cursor: TerminalCursor,
    pub cursor_blink: bool,
    /// The shell: "" for the login shell, else a path from `/etc/shells`
    /// (on Windows one of its named shells) or, with `shell_custom`, any path.
    pub shell: String,
    /// `shell` is a path the writer typed rather than one of the listed.
    pub shell_custom: bool,
    /// The typed shell's arguments, as a command line.
    pub shell_args: String,
    /// Start the shell as a login shell.
    pub login_shell: bool,
    pub start_in: TerminalStart,
    /// The folder of `TerminalStart::Custom`.
    pub start_folder: String,
    pub scrollback: u32,
    pub copy_on_select: bool,
    /// macOS: the Option key sends Escape-prefixed keys, as Meta does.
    pub option_as_meta: bool,
    /// Agents (ids from `mcp/agents.rs`) whose offer to connect to Lattice,
    /// shown when they start in the terminal, the writer turned off.
    pub agent_offer_off: Vec<String>,
}

impl Default for TerminalSettings {
    fn default() -> Self {
        TerminalSettings {
            scheme: TerminalScheme::FollowCodeTheme,
            mode: TerminalMode::FollowApp,
            higher_contrast: true,
            font_family: String::new(),
            font_size: TERMINAL_FONT_SIZE,
            line_height: TERMINAL_LINE_HEIGHT,
            ligatures: false,
            cursor: TerminalCursor::Bar,
            cursor_blink: true,
            shell: String::new(),
            shell_custom: false,
            shell_args: String::new(),
            login_shell: true,
            start_in: TerminalStart::Project,
            start_folder: String::new(),
            scrollback: TERMINAL_SCROLLBACK,
            copy_on_select: false,
            option_as_meta: false,
            agent_offer_off: Vec::new(),
        }
    }
}

fn text(value: Option<&Value>, limit: usize) -> String {
    value
        .and_then(Value::as_str)
        .map(|text| {
            text.chars()
                .filter(|c| !c.is_control())
                .take(limit)
                .collect()
        })
        .unwrap_or_default()
}

/// A number held in `range`, or `fallback` when it is not one.
fn number(value: Option<&Value>, fallback: f32, (min, max): (f32, f32)) -> f32 {
    js_number(value)
        .map(|number| (number as f32).clamp(min, max))
        .unwrap_or(fallback)
}

impl TerminalSettings {
    /// Read the stored object, each field on its own so one that is missing
    /// or unusable takes its default while the others keep the writer's.
    pub fn from_value(value: Option<&Value>) -> TerminalSettings {
        let defaults = TerminalSettings::default();
        let empty = Map::new();
        let fields = value.and_then(Value::as_object).unwrap_or(&empty);
        let field = |name: &str| fields.get(name);
        let flag =
            |name: &str, fallback: bool| field(name).and_then(Value::as_bool).unwrap_or(fallback);
        TerminalSettings {
            scheme: choice(field("scheme"), defaults.scheme),
            mode: choice(field("mode"), defaults.mode),
            higher_contrast: flag("higherContrast", defaults.higher_contrast),
            font_family: super::normalize_font_name(field("fontFamily")),
            font_size: number(
                field("fontSize"),
                defaults.font_size,
                TERMINAL_FONT_SIZE_RANGE,
            )
            .round(),
            line_height: (number(
                field("lineHeight"),
                defaults.line_height,
                TERMINAL_LINE_HEIGHT_RANGE,
            ) * 20.)
                .round()
                / 20.,
            ligatures: flag("ligatures", defaults.ligatures),
            cursor: choice(field("cursor"), defaults.cursor),
            cursor_blink: flag("cursorBlink", defaults.cursor_blink),
            shell: text(field("shell"), 1024),
            shell_custom: flag("shellCustom", defaults.shell_custom),
            shell_args: text(field("shellArgs"), 1024),
            login_shell: flag("loginShell", defaults.login_shell),
            start_in: choice(field("startIn"), defaults.start_in),
            start_folder: text(field("startFolder"), 1024),
            scrollback: number(
                field("scrollback"),
                defaults.scrollback as f32,
                (
                    TERMINAL_SCROLLBACK_RANGE.0 as f32,
                    TERMINAL_SCROLLBACK_RANGE.1 as f32,
                ),
            )
            .round() as u32,
            copy_on_select: flag("copyOnSelect", defaults.copy_on_select),
            option_as_meta: flag("optionAsMeta", defaults.option_as_meta),
            agent_offer_off: field("agentOfferOff")
                .and_then(Value::as_array)
                .map(|ids| {
                    ids.iter()
                        .filter_map(|id| id.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// The contrast ratio a program's colour is lifted to; 1 asks for none.
    pub fn minimum_contrast(&self) -> f32 {
        if self.higher_contrast {
            TERMINAL_MINIMUM_CONTRAST
        } else {
            1.
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_store_that_never_chose_reads_as_the_terminal_always_worked() {
        let read = TerminalSettings::from_value(None);
        assert_eq!(read, TerminalSettings::default());
        assert_eq!(read.font_size, 12.);
        assert_eq!(read.line_height, 1.2);
        assert_eq!(read.scrollback, 5000);
        assert_eq!(read.cursor, TerminalCursor::Bar);
        assert!(read.cursor_blink && read.higher_contrast && read.login_shell);
        assert!(!read.ligatures && !read.copy_on_select && !read.option_as_meta);
        assert_eq!(read.minimum_contrast(), 4.5);
    }

    #[test]
    fn each_field_is_read_on_its_own() {
        let read = TerminalSettings::from_value(Some(&json!({
            "scheme": "dracula",
            "mode": "light",
            "higherContrast": false,
            "fontFamily": " \"JetBrains Mono\" ",
            "fontSize": 99,
            "lineHeight": 1.33,
            "ligatures": true,
            "cursor": "pyramid",
            "shell": "/bin/bash",
            "shellCustom": "yes",
            "scrollback": "20000",
            "startIn": "home",
        })));
        assert_eq!(read.scheme, TerminalScheme::Dracula);
        assert_eq!(read.mode, TerminalMode::Light);
        assert!(!read.higher_contrast);
        assert_eq!(read.minimum_contrast(), 1.);
        assert_eq!(read.font_family, "JetBrains Mono");
        assert_eq!(read.font_size, 24.);
        assert_eq!(read.line_height, 1.35);
        assert!(read.ligatures);
        // An unknown choice and a non-boolean keep their defaults.
        assert_eq!(read.cursor, TerminalCursor::Bar);
        assert!(!read.shell_custom);
        assert_eq!(read.shell, "/bin/bash");
        assert_eq!(read.scrollback, 20_000);
        assert_eq!(read.start_in, TerminalStart::Home);
    }

    #[test]
    fn what_the_writer_changed_survives_a_save_and_a_reload() {
        let changed = TerminalSettings {
            scheme: TerminalScheme::TokyoNight,
            mode: TerminalMode::Dark,
            higher_contrast: false,
            font_family: "Menlo".into(),
            font_size: 15.,
            line_height: 1.5,
            ligatures: true,
            cursor: TerminalCursor::Underline,
            cursor_blink: false,
            shell: "/opt/homebrew/bin/nu".into(),
            shell_custom: true,
            shell_args: "--no-config -c 'echo hi'".into(),
            login_shell: false,
            start_in: TerminalStart::Custom,
            start_folder: "/Users/ada/Papers".into(),
            scrollback: 12_000,
            copy_on_select: true,
            option_as_meta: true,
            agent_offer_off: vec!["claude".into()],
        };
        let stored = serde_json::to_value(&changed).unwrap();
        assert_eq!(stored["scheme"], json!("tokyo-night"));
        assert_eq!(stored["startIn"], json!("custom"));
        assert_eq!(TerminalSettings::from_value(Some(&stored)), changed);
    }
}
