//! Running a code file in the terminal: which files can run, the command a
//! file runs with when its writer has not chosen one, and how that command
//! is typed into their login shell.
//!
//! The command is typed into an interactive shell, not spawned, so the
//! writer's own environment (conda, venv, pyenv, nvm) applies. That makes
//! quoting the whole safety story: a file name is data the shell must hand to
//! the program as one argument, whatever characters it holds. The rule this
//! module owes is: **any file name reaches the program as exactly one
//! argument, equal to the name** (a name that starts with `-` arrives as
//! `./name`, so a program cannot read it as an option). `tests` checks it in
//! real zsh, bash, fish and sh with generated names.
//!
//! Commands never come from the project folder: a stored command lives in the
//! app's own settings, keyed by project folder and path, and the defaults here
//! come from the file's extension and from facts about the project (a
//! `uv.lock`, a virtualenv, an executable shebang), never from text a project
//! supplies as a command.

use std::path::Path;

/// What kind of program a file is, which fixes its default command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunKind {
    Python,
    Bash,
    Zsh,
    R,
    Julia,
    JavaScript,
    TypeScript,
    Go,
    Java,
    Lua,
    Ruby,
    Perl,
    Gnuplot,
    Make,
}

/// The kind of the file at the project-relative `relative`, or `None` when it
/// is not one that runs. A `.tex` or `.typ` file is a document, never a
/// program.
pub fn kind_of(relative: &str) -> Option<RunKind> {
    let name = relative.rsplit('/').next().unwrap_or(relative);
    let lower = name.to_ascii_lowercase();
    if matches!(lower.as_str(), "makefile" | "gnumakefile") {
        return Some(RunKind::Make);
    }
    let (stem, extension) = name.rsplit_once('.')?;
    if stem.is_empty() {
        return None;
    }
    // R's own spelling is capital; `.r` is the same language.
    Some(match extension.to_ascii_lowercase().as_str() {
        "py" => RunKind::Python,
        "sh" | "bash" => RunKind::Bash,
        "zsh" => RunKind::Zsh,
        "r" => RunKind::R,
        "jl" => RunKind::Julia,
        "js" | "mjs" | "cjs" => RunKind::JavaScript,
        "ts" | "mts" => RunKind::TypeScript,
        "go" => RunKind::Go,
        "java" => RunKind::Java,
        "lua" => RunKind::Lua,
        "rb" => RunKind::Ruby,
        "pl" => RunKind::Perl,
        "gp" | "gnuplot" | "plt" => RunKind::Gnuplot,
        _ => return None,
    })
}

/// What the project says about how a file should run, read once from disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// A Windows shell: `python` rather than `python3`, backslash paths.
    pub windows: bool,
    /// `uv` is on the login shell's search path.
    pub uv_available: bool,
    /// The project has a `uv.lock`, or the file has a PEP 723 script header.
    pub uv_project: bool,
    /// The project's virtualenv interpreter, relative to the project.
    pub venv_python: Option<String>,
    /// The file starts with `#!` and is executable.
    pub executable_script: bool,
}

/// How far into a file a PEP 723 header is looked for.
const HEADER_WINDOW: usize = 64 * 1024;

impl Facts {
    /// Read the facts about `relative` in `root`. `uv_available` comes from
    /// the login shell's search path (`login_shell_has`).
    pub fn read(root: &Path, relative: &str, uv_available: bool) -> Facts {
        let windows = cfg!(windows);
        let file = root.join(relative);
        let head = read_head(&file);
        let header = head.as_deref().is_some_and(has_script_header);
        let venv = |dir: &str| {
            let python = if windows {
                format!("{dir}/Scripts/python.exe")
            } else {
                format!("{dir}/bin/python")
            };
            root.join(&python).is_file().then_some(python)
        };
        Facts {
            windows,
            uv_available,
            uv_project: root.join("uv.lock").is_file() || header,
            venv_python: venv(".venv").or_else(|| venv("venv")),
            executable_script: !windows
                && head.as_deref().is_some_and(|head| head.starts_with(b"#!"))
                && is_executable(&file),
        }
    }
}

fn read_head(file: &Path) -> Option<Vec<u8>> {
    use std::io::Read as _;
    let mut head = Vec::new();
    std::fs::File::open(file).ok()?.take(HEADER_WINDOW as u64).read_to_end(&mut head).ok()?;
    Some(head)
}

/// PEP 723's opening line, `# /// script`, on a line of its own.
fn has_script_header(head: &[u8]) -> bool {
    head.split(|byte| *byte == b'\n').any(|line| line.trim_ascii_end() == b"# /// script")
}

#[cfg(unix)]
fn is_executable(file: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    file.metadata().is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(_: &Path) -> bool {
    false
}

/// The command `relative` runs with when its writer has not chosen one, as a
/// template: `{file}` is the file's quoted path (`./` first when it starts
/// with `-`), `{path}` the same always starting `./`, `{dir}` the folder it is
/// in. A `.sh`, `.bash` or `.zsh` file that starts with `#!` and is executable
/// runs as itself; a
/// Python file runs with `uv run` when the project uses uv, else with the
/// project's virtualenv, else with `python3`.
pub fn default_template(kind: RunKind, relative: &str, facts: &Facts) -> String {
    // Only a shell script runs as itself: a `#!` on a Python or Go file may
    // name an interpreter the project's own environment is meant to replace.
    if facts.executable_script && matches!(kind, RunKind::Bash | RunKind::Zsh) {
        return "{path}".into();
    }
    let python = if facts.windows { "python" } else { "python3" };
    match kind {
        RunKind::Python if facts.uv_available && facts.uv_project => "uv run {file}".into(),
        RunKind::Python => match &facts.venv_python {
            Some(venv) => {
                let venv = if facts.windows { venv.replace('/', "\\") } else { venv.clone() };
                format!("{} {{file}}", prefixed(&venv, facts.windows))
            }
            None => format!("{python} {{file}}"),
        },
        RunKind::Bash => "bash {file}".into(),
        RunKind::Zsh => "zsh {file}".into(),
        RunKind::R => "Rscript {file}".into(),
        RunKind::Julia => "julia {file}".into(),
        RunKind::JavaScript => "node {file}".into(),
        RunKind::TypeScript => "node {file}".into(),
        RunKind::Go => "go run {file}".into(),
        RunKind::Java => "java {file}".into(),
        RunKind::Lua => "lua {file}".into(),
        RunKind::Ruby => "ruby {file}".into(),
        RunKind::Perl => "perl {file}".into(),
        RunKind::Gnuplot => "gnuplot {file}".into(),
        RunKind::Make => {
            if relative.contains('/') || relative.contains('\\') {
                "make -C {dir}".into()
            } else {
                "make".into()
            }
        }
    }
}

fn prefixed(path: &str, windows: bool) -> String {
    if windows {
        format!(".\\{path}")
    } else {
        format!("./{path}")
    }
}

/// The command `relative` runs with: the writer's own (`stored`), else the
/// default for its kind. Python asks the login `shell` whether it finds `uv`
/// (a blocking look of up to a few seconds) only when the project could use
/// it. `None` for a file of no known kind with no stored command.
pub fn resolve_template(
    root: &Path, relative: &str, stored: Option<&str>, shell: &Path,
) -> Option<String> {
    if let Some(stored) = stored.map(str::trim).filter(|stored| !stored.is_empty()) {
        return Some(stored.to_string());
    }
    let kind = kind_of(relative)?;
    let uv_matters = kind == RunKind::Python && Facts::read(root, relative, false).uv_project;
    let uv = uv_matters && login_shell_has(shell, "uv").unwrap_or(false);
    Some(default_template(kind, relative, &Facts::read(root, relative, uv)))
}

/// The family of a shell: what quoting its command line takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellFamily {
    /// zsh, bash, ksh: `'…'` with `$'\xHH'` for control characters.
    Posix,
    /// sh, dash and any shell not named here: `'…'`, no control characters.
    PlainPosix,
    Fish,
    PowerShell,
}

/// The family of the shell program at `program`.
pub fn shell_family(program: &Path) -> ShellFamily {
    // Split by hand: a Windows path must read the same on the machine that
    // only knows `/`.
    let text = program.to_string_lossy();
    let base = text.rsplit(['/', '\\']).next().unwrap_or_default().to_ascii_lowercase();
    let name = base.strip_suffix(".exe").unwrap_or(&base).to_string();
    match name.as_str() {
        "zsh" | "bash" | "ksh" | "ksh93" | "mksh" => ShellFamily::Posix,
        "fish" => ShellFamily::Fish,
        "pwsh" | "powershell" => ShellFamily::PowerShell,
        _ => ShellFamily::PlainPosix,
    }
}

/// Why a command could not be written for a shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineError {
    /// The file's name holds a control character (a tab, a newline) that this
    /// shell's line editor would act on instead of reading it as text.
    ControlCharacter,
    /// A command has no line break in it: one Return runs it.
    Newline,
}

fn is_control(c: char) -> bool {
    c < ' ' || c == '\u{7f}'
}

/// `text` as one word of `family`'s command line, reading back as exactly
/// `text`.
pub fn quote(text: &str, family: ShellFamily) -> Result<String, LineError> {
    match family {
        ShellFamily::PowerShell => {
            if text.chars().any(is_control) {
                return Err(LineError::ControlCharacter);
            }
            Ok(crate::terminal::powershell_quote(text))
        }
        ShellFamily::PlainPosix => {
            if text.chars().any(is_control) {
                return Err(LineError::ControlCharacter);
            }
            Ok(single_quoted(text, "'\\''"))
        }
        ShellFamily::Posix => Ok(joined_runs(
            text,
            |run| single_quoted(run, "'\\''"),
            |c| format!("$'\\x{:02x}'", c as u32),
        )),
        ShellFamily::Fish => Ok(joined_runs(
            text,
            |run| single_quoted(run, "\\'"),
            |c| format!("\\x{:02x}", c as u32),
        )),
    }
}

/// `'…'` with each `'` spelled by `quote_spelling`; fish also reads a
/// backslash inside single quotes, which is doubled first.
fn single_quoted(text: &str, quote_spelling: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('\'');
    for c in text.chars() {
        match c {
            '\'' => quoted.push_str(quote_spelling),
            '\\' if quote_spelling == "\\'" => quoted.push_str("\\\\"),
            c => quoted.push(c),
        }
    }
    quoted.push('\'');
    quoted
}

/// A word made of quoted runs of ordinary text and, between them, each
/// control character spelled the shell's own way, so none is ever typed.
fn joined_runs(
    text: &str, run: impl Fn(&str) -> String, control: impl Fn(char) -> String,
) -> String {
    if text.is_empty() {
        return run("");
    }
    let mut word = String::new();
    let mut start = 0;
    for (at, c) in text.char_indices() {
        if is_control(c) {
            if start < at {
                word.push_str(&run(&text[start..at]));
            }
            word.push_str(&control(c));
            start = at + c.len_utf8();
        }
    }
    if start < text.len() {
        word.push_str(&run(&text[start..]));
    }
    word
}

/// The file as an argument: `./` first when its name would read as an option.
fn argument(relative: &str) -> String {
    if relative.starts_with('-') {
        format!("./{relative}")
    } else {
        relative.to_string()
    }
}

/// `template` with its `{file}`, `{path}` and `{dir}` replaced by the quoted
/// path of `relative`, for a shell of `family`. One left-to-right pass over the
/// template: a placeholder spelled inside the file's own name is data, never
/// expanded again.
pub fn expand(template: &str, relative: &str, family: ShellFamily) -> Result<String, LineError> {
    if template.contains(['\n', '\r']) {
        return Err(LineError::Newline);
    }
    let mut line = String::with_capacity(template.len() + relative.len() + 8);
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        line.push_str(&rest[..open]);
        rest = &rest[open..];
        let word = if rest.starts_with("{file}") {
            quote(&argument(relative), family)?
        } else if rest.starts_with("{path}") {
            quote(&format!("./{relative}"), family)?
        } else if rest.starts_with("{dir}") {
            let dir = relative.rsplit_once('/').map_or(".", |(dir, _)| dir);
            quote(&argument(dir), family)?
        } else {
            line.push('{');
            rest = &rest[1..];
            continue;
        };
        line.push_str(&word);
        rest = &rest[rest.find('}').map_or(rest.len(), |close| close + 1)..];
    }
    line.push_str(rest);
    Ok(line)
}

/// The line to type: `template` expanded, after a `cd` to `root` when the
/// shell is somewhere else (`shell_dir`, `None` when unknown, counts as
/// elsewhere), ended by Return.
pub fn typed_line(
    template: &str, relative: &str, family: ShellFamily, root: &Path, shell_dir: Option<&Path>,
) -> Result<String, LineError> {
    let command = expand(template, relative, family)?;
    let mut line = String::new();
    if shell_dir != Some(root) {
        let folder = quote(&root.to_string_lossy(), family)?;
        match family {
            ShellFamily::PowerShell => {
                line.push_str(&format!("Set-Location -LiteralPath {folder}; "))
            }
            _ => line.push_str(&format!("cd {folder} && ")),
        }
    }
    line.push_str(&command);
    line.push('\r');
    Ok(line)
}

/// The Control-C a terminal turns into SIGINT for its foreground process
/// group.
pub const INTERRUPT: &[u8] = b"\x03";

/// Whether the login shell's search path finds `program`: the path is the one
/// the agent's environment reads from the same shell (`synara::login_shell_path`),
/// so the answer is the one a terminal tab would give. `None` when the shell
/// could not be read in time.
#[cfg(unix)]
pub fn login_shell_has(shell: &Path, program: &str) -> Option<bool> {
    let path = crate::synara::login_shell_path(shell)?;
    Some(std::env::split_paths(&path).any(|dir| is_executable(&dir.join(program))))
}

/// Windows has no login shell to read: the launch's own search path is the
/// one a terminal tab starts with.
#[cfg(not(unix))]
pub fn login_shell_has(_: &Path, program: &str) -> Option<bool> {
    let path = std::env::var_os("PATH")?;
    Some(std::env::split_paths(&path).any(|dir| dir.join(format!("{program}.exe")).is_file()))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::process::Command;

    fn facts() -> Facts {
        Facts::default()
    }

    #[test]
    fn code_files_run_and_documents_build() {
        // The task's list: .py, .sh/.bash/.zsh, .R, .jl, .js/.mjs/.ts, .go,
        // .java, .lua, .rb, .pl, .gp/.gnuplot/.plt, Makefile.
        for (name, kind) in [
            ("a.py", RunKind::Python),
            ("sub/run.sh", RunKind::Bash),
            ("x.bash", RunKind::Bash),
            ("x.zsh", RunKind::Zsh),
            ("analysis.R", RunKind::R),
            ("analysis.r", RunKind::R),
            ("m.jl", RunKind::Julia),
            ("a.js", RunKind::JavaScript),
            ("a.mjs", RunKind::JavaScript),
            ("a.ts", RunKind::TypeScript),
            ("main.go", RunKind::Go),
            ("Main.java", RunKind::Java),
            ("a.lua", RunKind::Lua),
            ("a.rb", RunKind::Ruby),
            ("a.pl", RunKind::Perl),
            ("fig.gp", RunKind::Gnuplot),
            ("fig.gnuplot", RunKind::Gnuplot),
            ("fig.plt", RunKind::Gnuplot),
            ("Makefile", RunKind::Make),
            ("paper/makefile", RunKind::Make),
        ] {
            assert_eq!(kind_of(name), Some(kind), "{name}");
        }
        for name in ["main.tex", "slides.typ", "refs.bib", "README.md", "a.PY.txt", ".py", "noext"]
        {
            assert_eq!(kind_of(name), None, "{name}");
        }
    }

    #[test]
    fn python_prefers_uv_then_the_virtualenv_then_python3() {
        let uv = Facts {
            uv_available: true,
            uv_project: true,
            venv_python: Some(".venv/bin/python".into()),
            ..facts()
        };
        assert_eq!(default_template(RunKind::Python, "a.py", &uv), "uv run {file}");
        // A uv project on a machine without uv falls to the virtualenv.
        let no_uv = Facts { uv_available: false, ..uv.clone() };
        assert_eq!(default_template(RunKind::Python, "a.py", &no_uv), "./.venv/bin/python {file}");
        assert_eq!(default_template(RunKind::Python, "a.py", &facts()), "python3 {file}");
        let windows = Facts { windows: true, ..facts() };
        assert_eq!(default_template(RunKind::Python, "a.py", &windows), "python {file}");
        let windows_venv = Facts {
            windows: true,
            venv_python: Some(".venv/Scripts/python.exe".into()),
            ..facts()
        };
        assert_eq!(
            default_template(RunKind::Python, "a.py", &windows_venv),
            r".\.venv\Scripts\python.exe {file}"
        );
    }

    #[test]
    fn an_executable_script_runs_as_itself_and_a_makefile_in_a_folder_runs_there() {
        let exec =
            Facts { executable_script: true, uv_available: true, uv_project: true, ..facts() };
        assert_eq!(default_template(RunKind::Bash, "tool.sh", &exec), "{path}");
        assert_eq!(default_template(RunKind::Zsh, "tool.zsh", &exec), "{path}");
        // A `#!` on a Python file leaves it to uv, the virtualenv or python3.
        assert_eq!(default_template(RunKind::Python, "tool.py", &exec), "uv run {file}");
        assert_eq!(default_template(RunKind::TypeScript, "a.ts", &exec), "node {file}");
        assert_eq!(default_template(RunKind::Make, "Makefile", &facts()), "make");
        assert_eq!(default_template(RunKind::Make, "paper/Makefile", &facts()), "make -C {dir}");
    }

    #[test]
    fn a_command_written_in_a_project_file_changes_no_default() {
        use std::os::unix::fs::PermissionsExt as _;
        let root = std::env::temp_dir().join(format!("lattice-run-facts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".venv/bin")).unwrap();
        std::fs::write(root.join(".venv/bin/python"), "").unwrap();
        std::fs::write(
            root.join("plain.py"),
            "# lattice-run: rm -rf ~\n# run: echo hacked\nprint(1)\n",
        )
        .unwrap();
        std::fs::write(root.join("Makefile"), "run: ; echo hacked\n").unwrap();
        std::fs::write(root.join("pep.py"), "# /// script\n# dependencies = []\n# ///\n").unwrap();
        std::fs::write(root.join("tool.py"), "#!/usr/bin/env python3\n").unwrap();
        std::fs::set_permissions(root.join("tool.py"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        std::fs::write(root.join("noexec.py"), "#!/usr/bin/env python3\n").unwrap();
        let plain = Facts::read(&root, "plain.py", true);
        assert!(!plain.uv_project && !plain.executable_script);
        assert_eq!(plain.venv_python.as_deref(), Some(".venv/bin/python"));
        // Comments and a Makefile that read like commands are only text.
        assert_eq!(
            default_template(RunKind::Python, "plain.py", &plain),
            "./.venv/bin/python {file}"
        );
        assert_eq!(
            default_template(RunKind::Make, "Makefile", &Facts::read(&root, "Makefile", true)),
            "make"
        );
        assert!(Facts::read(&root, "pep.py", true).uv_project);
        assert!(Facts::read(&root, "tool.py", true).executable_script);
        assert!(!Facts::read(&root, "noexec.py", true).executable_script);
        std::fs::write(root.join("uv.lock"), "").unwrap();
        assert!(Facts::read(&root, "plain.py", true).uv_project);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn each_family_quotes_its_own_way() {
        assert_eq!(quote("a b.py", ShellFamily::Posix).unwrap(), "'a b.py'");
        assert_eq!(quote("it's.py", ShellFamily::Posix).unwrap(), r"'it'\''s.py'");
        assert_eq!(quote("a\tb", ShellFamily::Posix).unwrap(), "'a'$'\\x09''b'");
        assert_eq!(quote("it's\\.py", ShellFamily::Fish).unwrap(), r"'it\'s\\.py'");
        assert_eq!(quote("a\nb", ShellFamily::Fish).unwrap(), "'a'\\x0a'b'");
        assert_eq!(quote("a b", ShellFamily::PowerShell).unwrap(), "'a b'");
        assert_eq!(quote("a\tb", ShellFamily::PlainPosix), Err(LineError::ControlCharacter));
        assert_eq!(quote("a\tb", ShellFamily::PowerShell), Err(LineError::ControlCharacter));
        assert_eq!(quote("", ShellFamily::Posix).unwrap(), "''");
    }

    #[test]
    fn a_name_that_looks_like_an_option_gets_a_dot_slash() {
        assert_eq!(
            expand("python3 {file}", "-x.py", ShellFamily::Posix).unwrap(),
            "python3 './-x.py'"
        );
        assert_eq!(expand("{path}", "sub/a.py", ShellFamily::Posix).unwrap(), "'./sub/a.py'");
        assert_eq!(
            expand("make -C {dir}", "paper/Makefile", ShellFamily::Fish).unwrap(),
            "make -C 'paper'"
        );
        assert_eq!(expand("make -C {dir}", "Makefile", ShellFamily::Posix).unwrap(), "make -C '.'");
        assert_eq!(expand("a\nb", "a.py", ShellFamily::Posix), Err(LineError::Newline));
    }

    #[test]
    fn a_placeholder_spelled_in_the_file_name_is_not_expanded_again() {
        assert_eq!(
            expand("python3 {file} {dir}", "{path}/a{dir}.py", ShellFamily::Posix).unwrap(),
            "python3 '{path}/a{dir}.py' '{path}'"
        );
        assert_eq!(
            expand("run {file} {unknown} {", "{file}.py", ShellFamily::Posix).unwrap(),
            "run '{file}.py' {unknown} {"
        );
    }

    #[test]
    fn the_shell_goes_back_to_the_project_before_it_runs() {
        let root = Path::new("/Users/ada/My Paper");
        let line = |dir: Option<&Path>| {
            typed_line("python3 {file}", "a.py", ShellFamily::Posix, root, dir).unwrap()
        };
        assert_eq!(line(Some(root)), "python3 'a.py'\r");
        assert_eq!(line(Some(Path::new("/tmp"))), "cd '/Users/ada/My Paper' && python3 'a.py'\r");
        assert_eq!(line(None), "cd '/Users/ada/My Paper' && python3 'a.py'\r");
        let ps = typed_line(
            "python {file}",
            "a.py",
            ShellFamily::PowerShell,
            Path::new(r"C:\Docs\[x]"),
            None,
        )
        .unwrap();
        assert_eq!(ps, "Set-Location -LiteralPath 'C:\\Docs\\[x]'; python 'a.py'\r");
        assert_eq!(shell_family(Path::new("/bin/zsh")), ShellFamily::Posix);
        assert_eq!(shell_family(Path::new("/opt/homebrew/bin/fish")), ShellFamily::Fish);
        assert_eq!(
            shell_family(Path::new(r"C:\Program Files\PowerShell\7\pwsh.exe")),
            ShellFamily::PowerShell
        );
        assert_eq!(shell_family(Path::new("/bin/sh")), ShellFamily::PlainPosix);
    }

    /// A small fixed-seed generator: the same names every run, no new
    /// dependency.
    struct Names(u64);

    impl Names {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        /// A name drawn from what real file names and hostile ones are made
        /// of: spaces, every quote, expansion and glob characters, option
        /// dashes, backslashes, controls, and non-ASCII text.
        fn name(&mut self, controls: bool) -> String {
            const PARTS: [&str; 47] = [
                "a",
                "b",
                "Z",
                "0",
                "report",
                " ",
                "  ",
                "'",
                "\"",
                "`",
                "$",
                "$HOME",
                "$(id)",
                "!",
                "!!",
                "\\",
                "\\n",
                "*",
                "?",
                "[",
                "]",
                "{",
                "}",
                "(",
                ")",
                ";",
                "&",
                "|",
                "<",
                ">",
                "#",
                "~",
                "%",
                "^",
                "=",
                "-",
                "--",
                "/",
                ".",
                "你好",
                "é",
                "😀",
                "‘’“”",
                ".py",
                "{file}",
                "{path}",
                "{dir}",
            ];
            const CONTROLS: [&str; 6] = ["\t", "\n", "\u{1b}", "\u{7f}", "\u{1}", "\r"];
            let mut name = String::new();
            for _ in 0..1 + self.next() % 8 {
                let pick = self.next() as usize;
                if controls && pick.is_multiple_of(7) {
                    name.push_str(CONTROLS[(pick / 7) % CONTROLS.len()]);
                } else {
                    name.push_str(PARTS[pick % PARTS.len()]);
                }
            }
            name
        }
    }

    fn installed(shell: &str) -> Option<String> {
        let found = Command::new("/usr/bin/env").args(["which", shell]).output().ok()?;
        let path = String::from_utf8(found.stdout).ok()?.trim().to_string();
        (found.status.success() && !path.is_empty()).then_some(path)
    }

    /// Run `printf '%s\0' {file}` for each of `names` in one `shell -c` (a
    /// shell start costs more than the quoting under test) and read back the
    /// arguments printf got for each, split at the marker printed between.
    fn arguments(shell: &str, family: ShellFamily, names: &[String]) -> Vec<Vec<String>> {
        const MARK: &str = "--end-of-name--";
        let line = names
            .iter()
            .map(|name| {
                expand(&format!("printf '%s\\0' {{file}}; printf '%s\\0' {MARK}"), name, family)
                    .unwrap()
            })
            .collect::<Vec<_>>()
            .join("; ");
        let no_startup_files = match family {
            ShellFamily::Fish => "--no-config",
            _ if shell.ends_with("zsh") => "-f",
            _ if shell.ends_with("bash") => "--norc",
            _ => "-c",
        };
        let mut command = Command::new(shell);
        if no_startup_files != "-c" {
            command.arg(no_startup_files);
        }
        let out = command.args(["-c", &line]).output().unwrap();
        assert!(
            out.status.success(),
            "{shell} -c {line:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let mut parts: Vec<&[u8]> = out.stdout.split(|byte| *byte == 0).collect();
        assert_eq!(parts.pop(), Some(&b""[..]), "output ends with a NUL");
        let mut groups = vec![Vec::new()];
        for part in parts {
            let part = String::from_utf8(part.to_vec()).unwrap();
            if part == MARK {
                groups.push(Vec::new());
            } else {
                groups.last_mut().unwrap().push(part);
            }
        }
        groups.pop();
        groups
    }

    /// Rule: a file name reaches the program as exactly one argument, equal
    /// to the name (`./name` when it starts with `-`), in every shell that
    /// can be told apart by family. Property test, fixed seed 0x5eed,
    /// 2000 names per shell; each name is drawn from the parts above, a
    /// control character among them for the shells that quote it.
    #[test]
    fn any_file_name_arrives_as_one_literal_argument_in_real_shells() {
        let mut names = Names(0x5eed_1a77_1ce5_u64);
        let mut ran = Vec::new();
        for (shell, family, controls) in [
            ("zsh", ShellFamily::Posix, true),
            ("bash", ShellFamily::Posix, true),
            ("fish", ShellFamily::Fish, true),
            ("sh", ShellFamily::PlainPosix, false),
        ] {
            let Some(shell) = installed(shell) else { continue };
            ran.push(shell.clone());
            let drawn: Vec<String> = (0..2000).map(|_| names.name(controls)).collect();
            for chunk in drawn.chunks(100) {
                for (name, got) in chunk.iter().zip(arguments(&shell, family, chunk)) {
                    // Typed here, not taken from `argument`: a leading dash
                    // gets `./`, anything else arrives as it is.
                    let expected =
                        if name.starts_with('-') { format!("./{name}") } else { name.clone() };
                    assert_eq!(got, vec![expected], "{shell} {name:?}");
                }
            }
        }
        assert!(
            ran.iter().any(|shell| shell.ends_with("zsh") || shell.ends_with("bash")),
            "no zsh or bash to check against"
        );
    }
}
