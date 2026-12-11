//! How a terminal's shell is started, for a host that runs the
//! pseudo-terminal itself: the GPUI app hands this to Zed's terminal, which
//! opens its own pty, so it cannot go through `pty::spawn_shell`.
//!
//! The program, its arguments and its environment are the ones
//! `pty::spawn_shell` (and `windows.rs` on Windows) give the Tauri app's
//! shells; keep the two in step.

use std::path::{Path, PathBuf};

/// The shell a terminal tab runs, and what it starts with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellLaunch {
    /// The writer's login shell (`/bin/zsh`), or PowerShell on Windows.
    pub program: PathBuf,
    /// `-l` on Unix, as every terminal app starts it.
    pub args: Vec<String>,
    /// Variables the shell starts with, over Lattice's own environment.
    pub env: Vec<(String, String)>,
    /// Variables of Lattice's own environment the shell must not inherit.
    pub env_remove: Vec<String>,
}

impl ShellLaunch {
    /// The program's name ("zsh"), for a terminal's tab.
    pub fn name(&self) -> String {
        self.program.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
    }
}

/// What the writer chose for the shell of a new terminal (Settings ›
/// Terminal › Shell). The default is the login shell with its login flag,
/// which is what [`shell_launch`] gives the Tauri app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellPreference {
    /// A program to run instead of the login shell, by path or, on Windows,
    /// by the name of one of [`shell_choices`].
    pub program: Option<String>,
    /// Arguments of a program the writer typed in themselves, written as a
    /// command line; empty otherwise.
    pub custom_args: String,
    /// Start Unix shells with `-l` (Git Bash with `--login`). PowerShell
    /// and cmd have no such mode and ignore it.
    pub login: bool,
}

impl Default for ShellPreference {
    fn default() -> Self {
        ShellPreference { program: None, custom_args: String::new(), login: true }
    }
}

/// A shell the writer can pick: its label and the value stored for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellChoice {
    /// What Settings shows: "zsh", "PowerShell 7".
    pub label: String,
    /// What a [`ShellPreference`] holds for it: an absolute path on Unix,
    /// one of `pwsh`, `powershell`, `cmd`, `git-bash` on Windows.
    pub program: String,
}

/// The shells this computer has, for Settings to list beside the login
/// shell: every absolute path in `/etc/shells` that is a file (so a zsh,
/// bash or fish the writer installed shows up), `nologin` and `false`
/// left out; on Windows PowerShell 7, Windows PowerShell, cmd and Git Bash
/// where they are installed.
pub fn shell_choices() -> Vec<ShellChoice> {
    #[cfg(unix)]
    {
        let listed = std::fs::read_to_string("/etc/shells").unwrap_or_default();
        shell_choices_from(&listed, |path| Path::new(path).is_file())
    }
    #[cfg(windows)]
    {
        super::windows::shell_choices()
    }
}

/// `/etc/shells`' text as choices: one per distinct absolute path that
/// `exists`, leaving out the programs that refuse a login.
#[cfg(any(unix, test))]
pub(crate) fn shell_choices_from(listed: &str, exists: impl Fn(&str) -> bool) -> Vec<ShellChoice> {
    let mut seen = std::collections::HashSet::new();
    listed
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with('/') && !line.starts_with('#'))
        .filter(|path| {
            let name = path.rsplit('/').next().unwrap_or_default();
            !matches!(name, "nologin" | "false" | "true" | "") && exists(path)
        })
        .filter(|path| seen.insert(path.to_string()))
        .map(|path| ShellChoice {
            label: path.rsplit('/').next().unwrap_or(path).to_string(),
            program: path.to_string(),
        })
        .collect()
}

/// A command line as the arguments it names: whitespace separates them,
/// single or double quotes keep one together and on Unix a backslash inside double
/// quotes (or outside any) escapes the next character, on Windows it is a path
/// separator. An unclosed quote
/// runs to the end.
pub fn split_args(line: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut started = false;
    let mut quote: Option<char> = None;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') | (None, '\\') if cfg!(unix) => {
                if let Some(next) = chars.next() {
                    current.push(next);
                    started = true;
                }
            }
            (Some(_), c) => current.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                started = true;
            }
            (None, c) if c.is_whitespace() => {
                if started {
                    args.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            (None, c) => {
                current.push(c);
                started = true;
            }
        }
    }
    if started {
        args.push(current);
    }
    args
}

/// How a new terminal's shell starts: the login shell with Lattice's search
/// path, the terminal type a modern emulator reports and `TERM_PROGRAM`
/// naming Lattice.
pub fn shell_launch() -> ShellLaunch {
    shell_launch_with(&ShellPreference::default())
}

/// [`shell_launch`] with the writer's choice of program, arguments and
/// login mode. A chosen program that is gone (an uninstalled shell) falls
/// back to the login shell, so a terminal always opens.
pub fn shell_launch_with(preference: &ShellPreference) -> ShellLaunch {
    let mut env = vec![
        ("TERM".to_string(), "xterm-256color".to_string()),
        ("COLORTERM".to_string(), "truecolor".to_string()),
        ("TERM_PROGRAM".to_string(), "Lattice".to_string()),
        ("TERM_PROGRAM_VERSION".to_string(), crate::VERSION.to_string()),
    ];
    #[cfg(unix)]
    {
        env.push(("PATH".to_string(), super::pty::starting_path().to_string_lossy().into_owned()));
        // A Finder launch has no locale; LC_CTYPE alone leaves messages in
        // the writer's language (pty.rs).
        if ["LC_ALL", "LC_CTYPE", "LANG"].iter().all(|name| std::env::var_os(name).is_none()) {
            env.push(("LC_CTYPE".to_string(), "UTF-8".to_string()));
        }
        let program = preference
            .program
            .as_deref()
            .map(PathBuf::from)
            .filter(|path| path.is_absolute() && path.is_file())
            .unwrap_or_else(super::pty::login_shell);
        let mut args = Vec::new();
        if preference.login {
            args.push("-l".to_string());
        }
        args.extend(split_args(&preference.custom_args));
        ShellLaunch { program, args, env, env_remove: vec!["LATTICE_PROJECT".to_string()] }
    }
    #[cfg(windows)]
    {
        env.push((
            "PATH".to_string(),
            crate::commands::child_path().to_string_lossy().into_owned(),
        ));
        let (program, mut args) = super::windows::chosen_shell(preference.program.as_deref())
            .unwrap_or_else(|| (super::windows::login_shell(), super::windows::powershell_args()));
        if preference.login
            && program.file_name().is_some_and(|name| name.eq_ignore_ascii_case("bash.exe"))
        {
            args.push("--login".to_string());
        }
        args.extend(split_args(&preference.custom_args));
        ShellLaunch { program, args, env, env_remove: vec!["LATTICE_PROJECT".to_string()] }
    }
}

/// Where Settings › Terminal starts a new terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartIn {
    Project,
    Home,
    Custom,
}

impl StartIn {
    /// The stored word (`project`, `home`, `custom`); anything else is the project.
    pub fn from_word(word: &str) -> Self {
        match word {
            "home" => StartIn::Home,
            "custom" => StartIn::Custom,
            _ => StartIn::Project,
        }
    }
}

/// The folder a new terminal starts in: the project's, the home folder, or
/// the one the writer typed (`~` is the home folder). A folder that is not
/// there opens the project's, so a terminal always starts.
pub fn start_folder(root: &Path, start: StartIn, custom: &str) -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from);
    let custom = custom.trim();
    let chosen = match start {
        StartIn::Project => None,
        StartIn::Home => home,
        StartIn::Custom if custom.is_empty() => None,
        StartIn::Custom => match (custom.strip_prefix('~'), home) {
            (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
                Some(home.join(rest.trim_start_matches(['/', '\\'])))
            }
            _ => Some(PathBuf::from(custom)),
        },
    };
    shell_cwd(&chosen.filter(|folder| folder.is_dir()).unwrap_or_else(|| root.to_path_buf()))
}

/// The project folder as a shell can start in it. The root is canonicalized,
/// which on Windows spells it `\\?\C:\…` (or `\\?\UNC\…`); PowerShell (and
/// conda's hook) does not accept that as a starting directory and falls back
/// to System32 or shows a `FileSystem::\\?\` prompt. The conversion is the
/// one Node's entry points get (`sidecar::node_script_path`): ordinary drive
/// and UNC spellings, UTF-16 kept whole, other namespaces left alone. Off
/// Windows the root is unchanged.
pub fn shell_cwd(root: &Path) -> PathBuf {
    crate::sidecar::node_script_path(root)
}

/// The PowerShell statement that moves a shell into `dir` literally.
/// Windows PowerShell 5.1 reads `[` and `]` in its inherited working
/// directory as wildcards and falls back to `System32\WindowsPowerShell\v1.0`
/// (Overleaf projects are often named "[EMNLP] …"), so the folder is also set
/// with `-LiteralPath` once the shell is up.
pub fn set_location_script(dir: &Path) -> String {
    format!("Set-Location -LiteralPath {}", powershell_quote(&dir.to_string_lossy()))
}

/// PowerShell reads the curly quotes `‘ ’ ‚ ‛` as `'` and `“ ” „` as `"`, so
/// either delimiter can be closed early by text that looks harmless.
const SINGLE_QUOTES: [char; 5] = ['\'', '\u{2018}', '\u{2019}', '\u{201A}', '\u{201B}'];
const DOUBLE_QUOTES: [char; 4] = ['"', '\u{201C}', '\u{201D}', '\u{201E}'];

/// `text` as one literal PowerShell string. Single quotes when the text has
/// none (nothing is special inside them); double quotes when it has single
/// quotes but no double ones, with `` ` `` and `$` escaped so nothing
/// expands; and with both, single quotes again with each single-quote
/// character doubled, which PowerShell reads as one.
pub fn powershell_quote(text: &str) -> String {
    if !text.contains(SINGLE_QUOTES) {
        return format!("'{text}'");
    }
    let (delimiter, special): (char, &[char]) =
        if text.contains(DOUBLE_QUOTES) { ('\'', &SINGLE_QUOTES) } else { ('"', &['`', '$']) };
    let mut quoted = String::with_capacity(text.len() + 8);
    quoted.push(delimiter);
    for c in text.chars() {
        if special.contains(&c) {
            quoted.push(if delimiter == '\'' { c } else { '`' });
        }
        quoted.push(c);
    }
    quoted.push(delimiter);
    quoted
}

#[cfg(test)]
mod set_location_tests {
    use super::{powershell_quote, set_location_script};
    use std::path::Path;

    #[test]
    fn brackets_stay_literal() {
        assert_eq!(
            set_location_script(Path::new(r"C:\Docs\[EMNLP] thesis")),
            r"Set-Location -LiteralPath 'C:\Docs\[EMNLP] thesis'"
        );
    }

    #[test]
    fn text_with_single_quotes_is_double_quoted_without_expansion() {
        assert_eq!(
            set_location_script(Path::new(r"C:\Docs\[EMNLP] Ada’s $HOME `n thesis")),
            "Set-Location -LiteralPath \"C:\\Docs\\[EMNLP] Ada’s `$HOME ``n thesis\""
        );
        assert_eq!(powershell_quote("Ada's ‘a’ ‚b‛"), "\"Ada's ‘a’ ‚b‛\"");
    }

    #[test]
    fn text_with_both_quote_kinds_doubles_every_single_quote() {
        assert_eq!(powershell_quote("Ada's “x” ’y‘ ‚z‛ $v"), "'Ada''s “x” ’’y‘‘ ‚‚z‛‛ $v'");
        assert_eq!(powershell_quote("a\"b'c"), "'a\"b''c'");
    }
}

/// A running process's name ("latexmk"), when it still exists: what closing
/// a terminal whose foreground job it leads would stop.
#[cfg(unix)]
pub fn process_name(pid: i32) -> Option<String> {
    super::pty::process_name(pid)
}

#[cfg(test)]
mod preference_tests {
    use super::*;

    #[test]
    fn a_command_line_splits_into_the_arguments_a_shell_would_see() {
        assert_eq!(
            split_args("  --no-config  -c 'echo hi there' "),
            ["--no-config", "-c", "echo hi there"]
        );
        assert_eq!(split_args(r#"'' x"#), ["", "x"]);
        assert!(split_args("   ").is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn on_unix_a_backslash_escapes_the_next_character() {
        assert_eq!(split_args(r#"-e "a \"b\" c" d\ e"#), ["-e", "a \"b\" c", "d e"]);
    }

    // As split_args documents: a folder typed with a trailing backslash keeps
    // it, and the quote right after it still closes, unlike the C runtime's
    // rule where `\"` is a literal quote.
    #[cfg(windows)]
    #[test]
    fn on_windows_a_backslash_is_a_path_separator() {
        assert_eq!(
            split_args(r#"-File "C:\Program Files\Lattice\init.ps1" C:\Users\Ada\"#),
            ["-File", r"C:\Program Files\Lattice\init.ps1", r"C:\Users\Ada\"]
        );
        assert_eq!(
            split_args(r#"-WorkingDirectory "C:\Users\Ada\My Papers\" -NoLogo"#),
            ["-WorkingDirectory", r"C:\Users\Ada\My Papers\", "-NoLogo"]
        );
    }

    #[test]
    fn etc_shells_lists_each_installed_shell_once() {
        let text = "# List of acceptable shells\n/bin/bash\n/bin/zsh\n/usr/bin/zsh\n/bin/zsh\n/usr/sbin/nologin\n/opt/gone/fish\nrbash\n/usr/bin/false\n";
        let choices = shell_choices_from(text, |path| path != "/opt/gone/fish");
        let listed: Vec<(&str, &str)> =
            choices.iter().map(|c| (c.label.as_str(), c.program.as_str())).collect();
        assert_eq!(listed, [("bash", "/bin/bash"), ("zsh", "/bin/zsh"), ("zsh", "/usr/bin/zsh")]);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_chosen_shell_runs_with_or_without_the_login_flag_and_its_own_arguments() {
        let chosen = |program: &str, custom_args: &str, login: bool| {
            shell_launch_with(&ShellPreference {
                program: Some(program.to_string()),
                custom_args: custom_args.to_string(),
                login,
            })
        };
        let bash = chosen("/bin/bash", "", true);
        assert_eq!(bash.program, Path::new("/bin/bash"));
        assert_eq!(bash.args, ["-l"]);
        assert_eq!(bash.name(), "bash");
        let plain = chosen("/bin/bash", "--norc", false);
        assert_eq!(plain.args, ["--norc"]);
        let both = chosen("/bin/sh", "-e 'x y'", true);
        assert_eq!(both.args, ["-l", "-e", "x y"]);
        // A shell that is not there opens the login shell instead.
        let gone = chosen("/opt/not-installed/fish", "", true);
        assert_eq!(gone.program, shell_launch().program);
    }

    #[test]
    fn the_shell_starts_as_a_login_shell_naming_lattice() {
        let launch = shell_launch();
        assert!(launch.program.is_absolute());
        assert_eq!(launch.args, ["-l"]);
        let get = |name: &str| {
            launch.env.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
        };
        assert_eq!(get("TERM_PROGRAM"), Some("Lattice"));
        assert_eq!(get("TERM"), Some("xterm-256color"));
        assert_eq!(get("COLORTERM"), Some("truecolor"));
        assert!(get("PATH").is_some_and(|path| !path.is_empty()));
        assert_eq!(launch.env_remove, ["LATTICE_PROJECT"]);
    }

    #[test]
    fn a_running_process_is_named() {
        let name = process_name(std::process::id() as i32);
        assert!(name.is_some_and(|name| !name.is_empty()));
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::shell_cwd;
    use std::path::Path;

    #[test]
    fn the_shell_starts_in_the_plain_spelling_of_the_project_folder() {
        for (root, plain) in [
            (r"\\?\C:\Users\Ada\Papers", r"C:\Users\Ada\Papers"),
            (r"\\?\D:\Lattice é 中文\Papers", r"D:\Lattice é 中文\Papers"),
            (r"\\?\UNC\server\share\Papers", r"\\server\share\Papers"),
            (r"C:\Users\Ada\Papers", r"C:\Users\Ada\Papers"),
            // Not a drive or a share: no plain spelling to give it.
            (r"\\?\Volume{abc}\Papers", r"\\?\Volume{abc}\Papers"),
        ] {
            assert_eq!(shell_cwd(Path::new(root)), Path::new(plain));
        }
    }
}
