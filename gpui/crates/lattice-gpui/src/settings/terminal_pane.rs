//! Settings › Terminal: the terminal's colours, face, cursor, shell and
//! behaviour. Appearance, font and cursor reach the terminals that are open
//! (`terminal/screen.rs` reads them as it draws); the shell, its starting
//! folder and the scrollback are read when a terminal starts
//! (`terminal/launch.rs`), which the rows that hold them say.

use gpui::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, Focusable as _,
    ParentElement as _, SharedString, Styled as _, Subscription, Window, div,
};
use gpui_kit::base::slider::{SliderEvent, SliderState};
use gpui_kit::component::input::{InputEvent, InputState};
use lattice_i18n::t;
use lattice_settings::{
    TERMINAL_FONT_SIZE_RANGE, TERMINAL_LINE_HEIGHT_RANGE, TERMINAL_SCROLLBACK, TerminalCursor,
    TerminalMode, TerminalScheme, TerminalSettings, TerminalStart,
};
use lattice_ui::components::{Field, Slider};

use super::{
    controls::{self, PageWidth, Row, Wrap},
    dialog::SettingsDialog,
    editor_pane::row,
    sliders::slider,
};

/// Scrollback lengths the row offers; a stored length between them is
/// listed too.
const SCROLLBACK_PRESETS: [u32; 7] = [1_000, 2_000, 5_000, 10_000, 20_000, 50_000, 100_000];

/// What the page keeps while Settings is open.
pub(super) struct TerminalFields {
    pub font_size: Entity<SliderState>,
    pub line_height: Entity<SliderState>,
    pub font_name: Entity<InputState>,
    pub shell_path: Entity<InputState>,
    pub shell_args: Entity<InputState>,
    pub start_folder: Entity<InputState>,
    /// The monospace faces this computer has, by name.
    pub fonts: Vec<String>,
    /// The shells this computer lists, beside the login shell.
    pub shells: Vec<lattice_core::terminal::ShellChoice>,
    /// A face is being typed by name ("Other font…").
    pub font_other: bool,
}

/// Faces whose names say they are fixed-width, or that are well known to be.
const KNOWN_MONOSPACE: &[&str] = &[
    "SF Mono",
    "Menlo",
    "Monaco",
    "Courier New",
    "Courier",
    "Andale Mono",
    "JetBrains Mono",
    "Fira Code",
    "Fira Mono",
    "Cascadia Code",
    "Cascadia Mono",
    "Source Code Pro",
    "IBM Plex Mono",
    "Hack",
    "Consolas",
    "Roboto Mono",
    "Inconsolata",
    "Iosevka",
    "Geist Mono",
    "Maple Mono",
    "Victor Mono",
    "Ubuntu Mono",
    "Lucida Console",
    "Ioskeley Mono",
];

/// The installed faces to offer: the well-known fixed-width ones and any
/// whose name says "Mono" or "Code". A face outside both is still one
/// "Other font…" away.
fn monospace_faces(installed: Vec<String>) -> Vec<String> {
    let mut faces: Vec<String> = installed
        .into_iter()
        .filter(|name| !name.starts_with('.'))
        .filter(|name| {
            let lower = name.to_lowercase();
            KNOWN_MONOSPACE
                .iter()
                .any(|known| known.eq_ignore_ascii_case(name))
                || lower.contains("mono")
                || lower.contains(" code")
                || lower.ends_with("code")
        })
        .collect();
    faces.sort_by_key(|name| name.to_lowercase());
    faces.dedup();
    faces
}

impl TerminalFields {
    pub(super) fn new(
        settings: &TerminalSettings,
        window: &mut Window,
        cx: &mut Context<SettingsDialog>,
    ) -> Self {
        let input = |value: &str,
                     placeholder: &'static str,
                     window: &mut Window,
                     cx: &mut Context<SettingsDialog>| {
            let value = value.to_owned();
            cx.new(move |cx| {
                let mut state = InputState::new(window, cx).placeholder(placeholder);
                state.set_value(value, window, cx);
                state
            })
        };
        let fonts = monospace_faces(cx.text_system().all_font_names());
        let font_other = !settings.font_family.is_empty() && !fonts.contains(&settings.font_family);
        let (size_min, size_max) = TERMINAL_FONT_SIZE_RANGE;
        let (line_min, line_max) = TERMINAL_LINE_HEIGHT_RANGE;
        Self {
            font_size: slider(size_min, size_max, 1., settings.font_size, cx),
            line_height: slider(line_min, line_max, 0.05, settings.line_height, cx),
            font_name: input(
                if font_other {
                    &settings.font_family
                } else {
                    ""
                },
                "JetBrains Mono",
                window,
                cx,
            ),
            shell_path: input(
                if settings.shell_custom {
                    &settings.shell
                } else {
                    ""
                },
                if cfg!(windows) {
                    r"C:\Tools\nu.exe"
                } else {
                    "/opt/homebrew/bin/nu"
                },
                window,
                cx,
            ),
            shell_args: input(&settings.shell_args, "--no-config", window, cx),
            start_folder: input(&settings.start_folder, "~/Projects", window, cx),
            fonts,
            shells: lattice_core::terminal::shell_choices(),
            font_other,
        }
    }

    /// What the page writes as the writer changes a field or drags a slider.
    pub(super) fn subscribe(&self, cx: &mut Context<SettingsDialog>) -> Vec<Subscription> {
        let on_slider = |state: &Entity<SliderState>,
                         field: fn(&mut TerminalSettings, f32),
                         cx: &mut Context<SettingsDialog>| {
            cx.subscribe(
                state,
                move |_: &mut SettingsDialog, _: Entity<SliderState>, event: &SliderEvent, cx| {
                    let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                    let value = value.start();
                    super::update(cx, |settings| field(&mut settings.terminal, value));
                },
            )
        };
        let on_text = |state: &Entity<InputState>,
                       field: fn(&mut TerminalSettings, String),
                       cx: &mut Context<SettingsDialog>| {
            cx.subscribe(
                state,
                move |_: &mut SettingsDialog, input: Entity<InputState>, event: &InputEvent, cx| {
                    if let InputEvent::Change = event {
                        let text = input.read(cx).value().to_string();
                        super::update(cx, |settings| field(&mut settings.terminal, text));
                    }
                },
            )
        };
        vec![
            on_slider(&self.font_size, |t, value| t.font_size = value.round(), cx),
            on_slider(
                &self.line_height,
                |t, value| t.line_height = (value * 20.).round() / 20.,
                cx,
            ),
            on_text(
                &self.font_name,
                |t, name| {
                    t.font_family = lattice_settings::normalize_font_name(Some(
                        &serde_json::Value::String(name),
                    ))
                },
                cx,
            ),
            on_text(
                &self.shell_path,
                |t, path| t.shell = path.trim().to_string(),
                cx,
            ),
            on_text(&self.shell_args, |t, args| t.shell_args = args, cx),
            on_text(&self.start_folder, |t, folder| t.start_folder = folder, cx),
        ]
    }

    /// An edit from outside (the file, another window) moves the sliders.
    pub(super) fn sync(&mut self, settings: &TerminalSettings, window: &mut Window, cx: &mut App) {
        for (state, value) in [
            (&self.font_size, settings.font_size),
            (&self.line_height, settings.line_height),
        ] {
            if state.read(cx).value().start() != value {
                state.update(cx, |state, cx| state.set_value(value, window, cx));
            }
        }
        if !self.font_name.read(cx).focus_handle(cx).is_focused(window)
            && !settings.font_family.is_empty()
        {
            self.font_other = !self.fonts.contains(&settings.font_family);
        }
    }
}

pub fn render(
    dialog: &mut SettingsDialog,
    width: PageWidth,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    let groups = vec![
        appearance(dialog, width, cx),
        font(dialog, width, cx),
        cursor(dialog, width, cx),
        shell(dialog, width, cx),
        behaviour(dialog, width, cx),
    ];
    controls::page(t!("Terminal"), width, groups, cx)
}

fn terminal(cx: &App) -> TerminalSettings {
    super::get(cx).terminal.clone()
}

fn appearance(
    dialog: &mut SettingsDialog,
    width: PageWidth,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    let settings = terminal(cx);
    let scheme = controls::select(
        "terminal-scheme",
        vec![
            (
                TerminalScheme::FollowCodeTheme,
                t!("Follow code theme").into(),
            ),
            (TerminalScheme::Vscode, "VS Code".into()),
            (TerminalScheme::Github, "GitHub".into()),
            (TerminalScheme::One, "One".into()),
            (TerminalScheme::Solarized, "Solarized".into()),
            (TerminalScheme::Catppuccin, "Catppuccin".into()),
            (TerminalScheme::TokyoNight, "Tokyo Night".into()),
            (TerminalScheme::Dracula, "Dracula".into()),
            (TerminalScheme::Nord, "Nord".into()),
            (TerminalScheme::Monokai, "Monokai".into()),
        ],
        settings.scheme,
        |scheme, _, cx| super::update(cx, |s| s.terminal.scheme = scheme),
    );
    let mode = controls::select(
        "terminal-mode",
        vec![
            (TerminalMode::FollowApp, t!("Follow the app").into()),
            (TerminalMode::Dark, t!("Always dark").into()),
            (TerminalMode::Light, t!("Always light").into()),
        ],
        settings.mode,
        |mode, _, cx| super::update(cx, |s| s.terminal.mode = mode),
    );
    let contrast = controls::switch(
        "terminal-contrast",
        settings.higher_contrast,
        false,
        |on, _, cx| super::update(cx, |s| s.terminal.higher_contrast = on),
    );
    let rows = vec![
        row(
            dialog,
            Row::new("terminal-scheme", t!("Color scheme"))
                .description(
                    t!("Follow code theme draws the terminal in the code theme’s colors, and a theme file’s terminal colors still apply."),
                    cx,
                )
                .control(scheme),
            width,
            cx,
        ),
        row(
            dialog,
            Row::new("terminal-mode", t!("Light or dark")).control(mode),
            width,
            cx,
        ),
        row(
            dialog,
            Row::new("terminal-contrast", t!("Higher contrast"))
                .description(
                    t!("Lifts a program’s color to a 4.5:1 contrast ratio on the terminal’s background, unless it asked for an exact color."),
                    cx,
                )
                .control(contrast)
                .wrap(Wrap::Never),
            width,
            cx,
        ),
    ];
    controls::first_group(Some(t!("Appearance").into()), rows, cx)
}

fn font(
    dialog: &mut SettingsDialog,
    width: PageWidth,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    let settings = terminal(cx);
    let faces = dialog.fields.terminal.fonts.clone();
    let other = dialog.fields.terminal.font_other;
    // "Follow the editor", each face, "Other font…": the index the select shows.
    let mut options: Vec<(usize, SharedString)> = vec![(0, t!("Follow the editor").into())];
    options.extend(
        faces
            .iter()
            .enumerate()
            .map(|(ix, name)| (ix + 1, SharedString::from(name.clone()))),
    );
    let other_index = faces.len() + 1;
    options.push((other_index, t!("Other font…").into()));
    let chosen = if other {
        other_index
    } else {
        faces
            .iter()
            .position(|name| *name == settings.font_family)
            .map_or(0, |ix| ix + 1)
    };
    let name_field = dialog.fields.terminal.font_name.clone();
    let this = cx.entity();
    let pick_faces = faces.clone();
    let face = controls::select(
        "terminal-font",
        options,
        chosen,
        move |choice, window, cx| {
            let other = choice == other_index;
            let typed = name_field.read(cx).value().trim().to_string();
            this.update(cx, |dialog, cx| {
                dialog.fields.terminal.font_other = other;
                cx.notify();
            });
            if other {
                name_field.update(cx, |input, cx| input.focus(window, cx));
            }
            let family = match choice {
                0 => String::new(),
                _ if other => typed,
                ix => pick_faces[ix - 1].clone(),
            };
            if other && family.is_empty() {
                return;
            }
            super::update(cx, |s| s.terminal.font_family = family);
        },
    );
    let mut rows = vec![row(
        dialog,
        Row::new("terminal-font", t!("Font"))
            .description(
                t!("Follow the editor uses the source editor’s font. The list shows the monospace fonts this computer has."),
                cx,
            )
            .control(face),
        width,
        cx,
    )];
    if other {
        let field = dialog.fields.terminal.font_name.clone();
        rows.push(
            Row::new("terminal-font-name", t!("Font name"))
                .control(div().w(controls::CONTROL_WIDTH).child(Field::new(&field)))
                .render(width, cx),
        );
    }
    let size = Slider::new(
        ElementId::Name("terminal-font-size-slider".into()),
        &dialog.fields.terminal.font_size,
    )
    .label(t!("Font size"))
    .readout(|value| format!("{}px", value.round()).into());
    let line = Slider::new(
        ElementId::Name("terminal-line-height-slider".into()),
        &dialog.fields.terminal.line_height,
    )
    .label(t!("Line height"))
    .readout(|value| format!("{value:.2}").into());
    rows.push(row(
        dialog,
        Row::new("terminal-font-size", t!("Font size"))
            .control(size)
            .wrap(Wrap::Line),
        width,
        cx,
    ));
    rows.push(row(
        dialog,
        Row::new("terminal-line-height", t!("Line height"))
            .control(line)
            .wrap(Wrap::Line),
        width,
        cx,
    ));
    let ligatures = controls::switch(
        "terminal-ligatures",
        settings.ligatures,
        false,
        |on, _, cx| super::update(cx, |s| s.terminal.ligatures = on),
    );
    rows.push(row(
        dialog,
        Row::new("terminal-ligatures", t!("Ligatures"))
            .description(
                t!("Joins sequences such as -> and != into one glyph in fonts that have them."),
                cx,
            )
            .control(ligatures)
            .wrap(Wrap::Never),
        width,
        cx,
    ));
    controls::group(Some(t!("Font").into()), rows, cx)
}

fn cursor(
    dialog: &mut SettingsDialog,
    width: PageWidth,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    let settings = terminal(cx);
    let shape = controls::select(
        "terminal-cursor",
        vec![
            (TerminalCursor::Bar, t!("Bar").into()),
            (TerminalCursor::Block, t!("Block").into()),
            (TerminalCursor::Underline, t!("Underline").into()),
        ],
        settings.cursor,
        |shape, _, cx| super::update(cx, |s| s.terminal.cursor = shape),
    );
    let blink = controls::switch(
        "terminal-cursor-blink",
        settings.cursor_blink,
        false,
        |on, _, cx| super::update(cx, |s| s.terminal.cursor_blink = on),
    );
    let rows = vec![
        row(
            dialog,
            Row::new("terminal-cursor", t!("Cursor shape"))
                .description(t!("A program can still ask for its own cursor."), cx)
                .control(shape),
            width,
            cx,
        ),
        row(
            dialog,
            Row::new("terminal-cursor-blink", t!("Cursor blink"))
                .control(blink)
                .wrap(Wrap::Never),
            width,
            cx,
        ),
    ];
    controls::group(Some(t!("Cursor").into()), rows, cx)
}

fn shell(
    dialog: &mut SettingsDialog,
    width: PageWidth,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    let settings = terminal(cx);
    let shells = dialog.fields.terminal.shells.clone();
    // "Login shell", each listed shell, "Custom…": the index the select shows.
    let custom_index = shells.len() + 1;
    let mut options: Vec<(usize, SharedString)> = vec![(0, t!("Login shell").into())];
    options.extend(
        shells
            .iter()
            .enumerate()
            .map(|(ix, shell)| (ix + 1, SharedString::from(shell.label.clone()))),
    );
    options.push((custom_index, t!("Custom…").into()));
    let listed = shells
        .iter()
        .position(|shell| shell.program == settings.shell);
    let custom = settings.shell_custom || (!settings.shell.is_empty() && listed.is_none());
    let chosen = if custom {
        custom_index
    } else {
        listed.map_or(0, |ix| ix + 1)
    };
    let path_field = dialog.fields.terminal.shell_path.clone();
    let pick_shells = shells.clone();
    let program = controls::select(
        "terminal-shell",
        options,
        chosen,
        move |choice, window, cx| {
            if choice == custom_index {
                let typed = path_field.read(cx).value().trim().to_string();
                path_field.update(cx, |input, cx| input.focus(window, cx));
                super::update(cx, |s| {
                    s.terminal.shell_custom = true;
                    s.terminal.shell = typed;
                });
            } else {
                let program = match choice {
                    0 => String::new(),
                    ix => pick_shells[ix - 1].program.clone(),
                };
                super::update(cx, |s| {
                    s.terminal.shell_custom = false;
                    s.terminal.shell = program;
                });
            }
        },
    );
    let mut rows = vec![row(
        dialog,
        Row::new("terminal-shell", t!("Shell"))
            .description(
                t!("The login shell is the one in your account. Applies to new terminals; a terminal that is open keeps its shell."),
                cx,
            )
            .control(program),
        width,
        cx,
    )];
    if custom {
        let path = dialog.fields.terminal.shell_path.clone();
        rows.push(row(
            dialog,
            Row::new("terminal-shell-path", t!("Shell path"))
                .control(div().w(controls::CONTROL_WIDTH).child(Field::new(&path))),
            width,
            cx,
        ));
        let args = dialog.fields.terminal.shell_args.clone();
        rows.push(row(
            dialog,
            Row::new("terminal-shell-args", t!("Shell arguments"))
                .description(
                    t!("Written as a command line; quotes keep an argument together."),
                    cx,
                )
                .control(div().w(controls::CONTROL_WIDTH).child(Field::new(&args))),
            width,
            cx,
        ));
    }
    let login = controls::switch(
        "terminal-login",
        settings.login_shell,
        false,
        |on, _, cx| super::update(cx, |s| s.terminal.login_shell = on),
    );
    rows.push(row(
        dialog,
        Row::new("terminal-login", t!("Start as a login shell"))
            .description(
                t!("Reads your profile, so tools such as conda and pyenv are set up. Applies to new terminals, and to zsh, bash, fish and Git Bash."),
                cx,
            )
            .control(login)
            .wrap(Wrap::Never),
        width,
        cx,
    ));
    let start = controls::select(
        "terminal-start",
        vec![
            (TerminalStart::Project, t!("Project folder").into()),
            (TerminalStart::Home, t!("Home folder").into()),
            (TerminalStart::Custom, t!("Other folder…").into()),
        ],
        settings.start_in,
        |start, _, cx| super::update(cx, |s| s.terminal.start_in = start),
    );
    rows.push(row(
        dialog,
        Row::new("terminal-start", t!("Starting folder"))
            .description(t!("Applies to new terminals."), cx)
            .control(start),
        width,
        cx,
    ));
    if settings.start_in == TerminalStart::Custom {
        let folder = dialog.fields.terminal.start_folder.clone();
        rows.push(row(
            dialog,
            Row::new("terminal-start-folder", t!("Folder"))
                .description(
                    t!("A folder that is not there opens the project folder."),
                    cx,
                )
                .control(div().w(controls::CONTROL_WIDTH).child(Field::new(&folder))),
            width,
            cx,
        ));
    }
    controls::group(Some(t!("Shell").into()), rows, cx)
}

fn behaviour(
    dialog: &mut SettingsDialog,
    width: PageWidth,
    cx: &mut Context<SettingsDialog>,
) -> AnyElement {
    let settings = terminal(cx);
    let mut lengths: Vec<u32> = SCROLLBACK_PRESETS.to_vec();
    if !lengths.contains(&settings.scrollback) {
        lengths.push(settings.scrollback);
        lengths.sort_unstable();
    }
    let scrollback = controls::select(
        "terminal-scrollback",
        lengths
            .into_iter()
            .map(|lines| {
                let label = if lines == TERMINAL_SCROLLBACK {
                    t!("{count} lines (default)", count = lines)
                } else {
                    t!("{count} lines", count = lines)
                };
                (lines, SharedString::from(label))
            })
            .collect(),
        settings.scrollback,
        |lines, _, cx| super::update(cx, |s| s.terminal.scrollback = lines),
    );
    let copy = controls::switch(
        "terminal-copy-on-select",
        settings.copy_on_select,
        false,
        |on, _, cx| super::update(cx, |s| s.terminal.copy_on_select = on),
    );
    let mut rows = vec![
        row(
            dialog,
            Row::new("terminal-scrollback", t!("Scrollback"))
                .description(
                    t!("Lines kept above the screen. Applies to new terminals."),
                    cx,
                )
                .control(scrollback),
            width,
            cx,
        ),
        row(
            dialog,
            Row::new("terminal-copy-on-select", t!("Copy on select"))
                .description(t!("Selecting text copies it to the clipboard."), cx)
                .control(copy)
                .wrap(Wrap::Never),
            width,
            cx,
        ),
    ];
    if cfg!(target_os = "macos") {
        let meta = controls::switch(
            "terminal-option-meta",
            settings.option_as_meta,
            false,
            |on, _, cx| super::update(cx, |s| s.terminal.option_as_meta = on),
        );
        rows.push(row(
            dialog,
            Row::new("terminal-option-meta", t!("Option key as Meta"))
                .description(
                    t!("⌥ sends Escape-prefixed keys, as shells and editors in the terminal expect Meta to. It stops ⌥ from typing special characters."),
                    cx,
                )
                .control(meta)
                .wrap(Wrap::Never),
            width,
            cx,
        ));
    }
    controls::group(Some(t!("Behavior").into()), rows, cx)
}

#[cfg(test)]
mod tests {
    use super::monospace_faces;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn the_list_keeps_fixed_width_faces_by_name_and_drops_the_rest() {
        let installed = names(&[
            "Helvetica Neue",
            ".SF NS Mono",
            "Menlo",
            "JetBrains Mono",
            "SF Pro",
            "Lucida Console",
            "Noto Sans Mono CJK SC",
            "Source Code Pro",
            "Menlo",
        ]);
        assert_eq!(
            monospace_faces(installed),
            names(&[
                "JetBrains Mono",
                "Lucida Console",
                "Menlo",
                "Noto Sans Mono CJK SC",
                "Source Code Pro"
            ])
        );
    }
}
