//! Starting a terminal's shell through Zed's terminal, as the Tauri app
//! starts it through lattice-core (`terminal/pty.rs`): the shell Settings ›
//! Terminal chose (the writer's login shell unless it names another), in the
//! folder it chose (the project folder unless it names another), with Lattice's search path and naming
//! Lattice as the terminal program.
//!
//! Zed's `TerminalBuilder` opens the pty and adds its own variables after
//! the ones it is handed (`ZED_TERM`, `TERM_PROGRAM=zed`, a `LANG` when
//! Lattice has none), and alacritty adds its window id and takes `HOME`
//! from the account record. A shell's startup files read those, so on Unix
//! the shell is started through `env`, which sets Lattice's and removes
//! Zed's and alacritty's before it runs the shell in its own place, and
//! PowerShell does the same itself before its prompt; `HOME` is handed over
//! as Lattice has it.

use std::{collections::HashMap, path::Path, process::ExitStatus};

use anyhow::Result;
use gpui::{App, Task};
use task::Shell;
use terminal::{TerminalBuilder, terminal_settings::AlternateScroll};
use util::paths::PathStyle;

/// The program and arguments that run `launch`'s shell with its own
/// environment, whatever Zed's terminal adds to the one it is given.
#[cfg(unix)]
fn command(launch: &lattice_core::terminal::ShellLaunch, _cwd: &Path) -> (String, Vec<String>) {
    command_with_bin(launch, &crate::structured::resources::app_dirs().data)
}

/// `command`, with the folder holding the bridge link on the shell's `PATH`:
/// `lattice-mcp-bridge setup` typed in this terminal needs no path. It goes
/// into `launch.env`'s `PATH`, because `env` applies those arguments after
/// the environment Zed's terminal is given and so replaces any `PATH` there.
#[cfg(unix)]
fn command_with_bin(
    launch: &lattice_core::terminal::ShellLaunch,
    data: &Path,
) -> (String, Vec<String>) {
    let mut args = Vec::new();
    let mut unset = |name: &str| {
        args.push("-u".to_string());
        args.push(name.to_string());
    };
    for name in ["ZED_TERM", "ALACRITTY_WINDOW_ID", "WINDOWID"] {
        unset(name);
    }
    for name in &launch.env_remove {
        unset(name);
    }
    // Zed's fallback locale; Lattice's own (`LC_CTYPE`) is in `launch.env`.
    if std::env::var_os("LANG").is_none() {
        unset("LANG");
    }
    args.extend(launch.env.iter().map(|(key, value)| {
        let value = if key == "PATH" {
            crate::mcp::agents::with_bin_on_path(data, Some(value.into())).unwrap_or(value.clone())
        } else {
            value.clone()
        };
        format!("{key}={value}")
    }));
    args.push(launch.program.to_string_lossy().into_owned());
    args.extend(launch.args.iter().cloned());
    ("/usr/bin/env".to_string(), args)
}

#[cfg(not(unix))]
fn command(launch: &lattice_core::terminal::ShellLaunch, cwd: &Path) -> (String, Vec<String>) {
    let name = launch.name().to_ascii_lowercase();
    if name.starts_with("powershell") || name.starts_with("pwsh") {
        powershell_command(launch, std::env::var_os("LANG").is_some(), cwd)
    } else {
        // cmd and Git Bash have no PowerShell prompt to clean up: they start
        // as chosen, in the folder the terminal was given.
        (
            launch.program.to_string_lossy().into_owned(),
            launch.args.clone(),
        )
    }
}

/// PowerShell has no `env` to start it through, so before its prompt it
/// takes back the variables Zed's terminal overwrote and removes Zed's and
/// alacritty's itself. The rest of Lattice's, `PATH` among them, arrive
/// through the environment before the profile runs and build on it.
#[cfg_attr(unix, allow(dead_code))]
fn powershell_command(
    launch: &lattice_core::terminal::ShellLaunch,
    has_lang: bool,
    cwd: &Path,
) -> (String, Vec<String>) {
    let quote = lattice_core::terminal::powershell_quote;
    let mut remove: Vec<&str> = vec!["ZED_TERM", "ALACRITTY_WINDOW_ID", "WINDOWID"];
    remove.extend(launch.env_remove.iter().map(String::as_str));
    if !has_lang {
        remove.push("LANG");
    }
    let mut script: Vec<String> = remove
        .into_iter()
        .map(|name| {
            format!(
                "Remove-Item -LiteralPath {} -ErrorAction SilentlyContinue",
                quote(&format!("Env:{name}"))
            )
        })
        .collect();
    let overwritten = ["TERM", "COLORTERM", "TERM_PROGRAM", "TERM_PROGRAM_VERSION"];
    script.extend(
        launch
            .env
            .iter()
            .filter(|(name, _)| overwritten.contains(&name.as_str()))
            .map(|(name, value)| {
                format!(
                    "Set-Item -LiteralPath {} -Value {}",
                    quote(&format!("Env:{name}")),
                    quote(value)
                )
            }),
    );
    // Windows PowerShell 5.1 reads `[` and `]` in its inherited working
    // directory as wildcards and falls back to its own folder, so a project
    // such as "[EMNLP] …" would open in System32. Move there literally.
    script.push(lattice_core::terminal::set_location_script(cwd));
    let mut args = launch.args.clone();
    args.push("-Command".to_string());
    args.push(script.join("; "));
    (launch.program.to_string_lossy().into_owned(), args)
}

/// What Settings › Terminal chose for the shell, as lattice-core starts it.
fn shell_preference(
    settings: &lattice_settings::TerminalSettings,
) -> lattice_core::terminal::ShellPreference {
    lattice_core::terminal::ShellPreference {
        program: (!settings.shell.is_empty()).then(|| settings.shell.clone()),
        custom_args: if settings.shell_custom {
            settings.shell_args.clone()
        } else {
            String::new()
        },
        login: settings.login_shell,
    }
}

/// Where a new terminal starts: the project folder, the home folder or the
/// folder the writer typed. A folder that is not there opens the project's,
/// so a terminal always starts.
fn starting_folder(
    settings: &lattice_settings::TerminalSettings,
    root: &Path,
) -> std::path::PathBuf {
    use lattice_settings::TerminalStart;
    let chosen = match settings.start_in {
        TerminalStart::Project => None,
        TerminalStart::Home => std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .map(std::path::PathBuf::from),
        TerminalStart::Custom => (!settings.start_folder.trim().is_empty())
            .then(|| expand_home(settings.start_folder.trim())),
    };
    match chosen.filter(|folder| folder.is_dir()) {
        Some(folder) => lattice_core::terminal::shell_cwd(&folder),
        None => lattice_core::terminal::shell_cwd(root),
    }
}

/// `~` and `~/x` as the home folder spells them.
fn expand_home(text: &str) -> std::path::PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    match (text.strip_prefix('~'), home) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            std::path::PathBuf::from(home).join(rest.trim_start_matches(['/', '\\']))
        }
        _ => std::path::PathBuf::from(text),
    }
}

/// Start a shell in `root`. `exited` hears how it ended: its status, or
/// `None` when it was ended from here.
pub fn start(
    root: &Path,
    window_id: u64,
    exited: async_channel::Sender<Option<ExitStatus>>,
    cx: &App,
) -> (String, Task<Result<TerminalBuilder>>) {
    let settings = crate::settings::get(cx).terminal.clone();
    let launch = lattice_core::terminal::shell_launch_with(&shell_preference(&settings));
    let name = launch.name();
    // The plain spelling of the canonical root: PowerShell will not start
    // in a `\\?\` folder (lattice-core's `shell_cwd`).
    let cwd = starting_folder(&settings, root);
    let (program, args) = command(&launch, &cwd);
    let mut env: HashMap<String, String> = HashMap::default();
    if let Some(home) = std::env::var_os("HOME") {
        env.insert("HOME".into(), home.to_string_lossy().into_owned());
    }
    #[cfg(not(unix))]
    env.extend(launch.env.iter().cloned());
    let task = TerminalBuilder::new(
        Some(cwd),
        terminal::TerminalMode::interactive_with_completion(exited),
        Shell::WithArguments {
            program,
            args,
            title_override: Some(name.clone()),
        },
        env.into_iter().collect(),
        super::screen::cursor_shape(settings.cursor),
        AlternateScroll::On,
        Some(settings.scrollback as usize),
        Vec::new(),
        std::time::Duration::from_millis(0),
        false,
        window_id,
        cx,
        Vec::new(),
        PathStyle::local(),
    );
    (name, task)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn powershell_takes_back_zeds_variables_and_leaves_path_to_the_profile() {
        let launch = lattice_core::terminal::ShellLaunch {
            program: "powershell.exe".into(),
            args: vec!["-NoLogo".into(), "-NoExit".into()],
            env: vec![
                ("TERM_PROGRAM".into(), "Lattice".into()),
                ("TERM_PROGRAM_VERSION".into(), "it's 1.0".into()),
                ("PATH".into(), r"C:\Program Files\TeX;C:\bin".into()),
            ],
            env_remove: vec!["LATTICE_PROJECT".into()],
        };
        let cwd = Path::new(r"C:\Docs\[EMNLP] Ada's thesis");
        let (program, args) = powershell_command(&launch, true, cwd);
        assert_eq!(program, "powershell.exe");
        assert_eq!(args[..3], ["-NoLogo", "-NoExit", "-Command"]);
        assert_eq!(args.len(), 4);
        let statements: Vec<&str> = args[3].split("; ").collect();
        assert_eq!(
            statements,
            [
                "Remove-Item -LiteralPath 'Env:ZED_TERM' -ErrorAction SilentlyContinue",
                "Remove-Item -LiteralPath 'Env:ALACRITTY_WINDOW_ID' -ErrorAction SilentlyContinue",
                "Remove-Item -LiteralPath 'Env:WINDOWID' -ErrorAction SilentlyContinue",
                "Remove-Item -LiteralPath 'Env:LATTICE_PROJECT' -ErrorAction SilentlyContinue",
                "Set-Item -LiteralPath 'Env:TERM_PROGRAM' -Value 'Lattice'",
                "Set-Item -LiteralPath 'Env:TERM_PROGRAM_VERSION' -Value \"it's 1.0\"",
                r#"Set-Location -LiteralPath "C:\Docs\[EMNLP] Ada's thesis""#,
            ]
        );
        let (_, args) = powershell_command(&launch, false, cwd);
        assert!(args[3].contains("Remove-Item -LiteralPath 'Env:LANG'"));
    }

    #[cfg(unix)]
    #[test]
    fn the_shell_runs_through_env_with_lattices_variables() {
        let launch = lattice_core::terminal::ShellLaunch {
            program: "/bin/zsh".into(),
            args: vec!["-l".into()],
            env: vec![("TERM_PROGRAM".into(), "Lattice".into())],
            env_remove: vec!["LATTICE_PROJECT".into()],
        };
        let (program, args) = command(&launch, Path::new("/project"));
        assert_eq!(program, "/usr/bin/env");
        let joined = args.join(" ");
        assert!(joined.contains("-u ZED_TERM"));
        assert!(joined.contains("-u LATTICE_PROJECT"));
        assert!(
            joined.ends_with("TERM_PROGRAM=Lattice /bin/zsh -l"),
            "{joined}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_shells_path_carries_the_folder_with_the_bridge_link() {
        let launch = lattice_core::terminal::ShellLaunch {
            program: "/bin/zsh".into(),
            args: vec!["-l".into()],
            env: vec![("PATH".into(), "/usr/bin:/bin".into())],
            env_remove: vec![],
        };
        let (_, args) = command_with_bin(&launch, Path::new("/data/Lattice"));
        assert!(
            args.contains(&"PATH=/data/Lattice/bin:/usr/bin:/bin".to_string()),
            "{args:?}"
        );
    }
}
