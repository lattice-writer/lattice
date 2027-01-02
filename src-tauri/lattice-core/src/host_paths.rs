//! Home folders and diagnostic path spelling across desktop hosts.
use std::path::PathBuf;

pub(crate) fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    return windows_home(
        std::env::var_os("USERPROFILE"),
        std::env::var_os("HOMEDRIVE"),
        std::env::var_os("HOMEPATH"),
    );
    #[cfg(not(windows))]
    std::env::var_os("HOME").filter(|value| !value.is_empty()).map(PathBuf::from)
}

#[cfg(any(windows, test))]
fn windows_home(
    profile: Option<std::ffi::OsString>, drive: Option<std::ffi::OsString>,
    path: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    profile
        .filter(|value| !value.is_empty())
        .or_else(|| {
            let mut drive = drive.filter(|value| !value.is_empty())?;
            drive.push(path.filter(|value| !value.is_empty())?);
            Some(drive)
        })
        .map(PathBuf::from)
}

/// This build's folder in the one the XDG variable `variable` names, or in
/// `default` of the home folder, where Tauri's `app_data_dir` and
/// `app_cache_dir` are too. `earlier` is where versions up to 0.43.0 made it:
/// a folder already there is still used, for it holds what the writer allowed
/// (shell escape, the agent's folders) and the tools installed in it. Not once
/// shell escape's answers have been kept in the XDG data folder: an earlier
/// version run after that makes the folder anew, without what was refused
/// here. That the data folder is there says nothing, as Tauri makes it too.
#[cfg(target_os = "linux")]
pub(crate) fn linux_app_folder(variable: &str, default: &str, earlier: &str) -> Option<PathBuf> {
    linux_app_folder_in(
        |variable| std::env::var_os(variable).map(PathBuf::from),
        home_dir(),
        (variable, default),
        earlier,
        crate::app_identity::identifier(),
    )
}

#[cfg(target_os = "linux")]
fn linux_app_folder_in(
    named: impl Fn(&str) -> Option<PathBuf>, home: Option<PathBuf>,
    (variable, default): (&str, &str), earlier: &str, identifier: &str,
) -> Option<PathBuf> {
    let xdg = |variable: &str, default: &str| {
        // The XDG specification has a relative path ignored.
        named(variable)
            .filter(|folder| folder.is_absolute())
            .or_else(|| home.as_ref().map(|home| home.join(default)))
            .map(|folder| folder.join(identifier))
    };
    // The data folder answers for the cache too: the two stay on one side.
    let used = xdg("XDG_DATA_HOME", ".local/share")
        .is_some_and(|data| crate::project::shell_escape_kept_in(&data, identifier));
    let earlier = home.as_ref().map(|home| home.join(earlier).join(identifier));
    earlier.filter(|folder| !used && folder.is_dir()).or_else(|| xdg(variable, default))
}

/// Redact both path separators and Windows' extended-length spelling, also
/// when a diagnostic was serialized once already and escaped its backslashes.
pub(crate) fn redact_home(text: &str, home: &str) -> String {
    if home.len() <= 1 {
        return text.to_string();
    }
    let windows = home.contains('\\') || home.as_bytes().get(1) == Some(&b':');
    if !windows {
        return text.replace(home, "~");
    }
    let normal = home
        .strip_prefix(r"\\?\UNC\")
        .map(|rest| format!(r"\\{rest}"))
        .unwrap_or_else(|| home.strip_prefix(r"\\?\").unwrap_or(home).to_string());
    let back = normal.replace('/', r"\");
    let extended = if let Some(unc) = back.strip_prefix(r"\\") {
        format!(r"\\?\UNC\{unc}")
    } else {
        format!(r"\\?\{back}")
    };
    let mut spellings = [
        extended.replace('\\', r"\\"),
        extended,
        back.replace('\\', r"\\"),
        back,
        normal.replace('\\', "/"),
    ];
    spellings.sort_by_key(|path| std::cmp::Reverse(path.len()));
    let pattern = format!(
        "(?i){}",
        spellings.iter().map(|path| regex::escape(path)).collect::<Vec<_>>().join("|")
    );
    regex::Regex::new(&pattern).expect("escaped path spellings").replace_all(text, "~").into_owned()
}

#[cfg(any(windows, test))]
pub(crate) fn tex_path(path: &std::path::Path) -> String {
    let text = path.to_string_lossy();
    let normal = if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        text.strip_prefix(r"\\?\").unwrap_or(&text).to_string()
    };
    normal.replace('\\', "/")
}

/// `path` for a log line. On Windows `fs::canonicalize` spells every project
/// root `\\?\C:\…`, which reads as noise in the log and does not paste into
/// Explorer, so the prefix is dropped: `\\?\C:\…` becomes `C:\…` and
/// `\\?\UNC\server\…` becomes `\\server\…`. Any other `\\?\` path, such as
/// `\\?\Volume{…}\…`, keeps its prefix, which without a drive letter after
/// it would read like a relative path.
pub(crate) fn log_path(path: &std::path::Path) -> String {
    let text = path.to_string_lossy();
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{unc}");
    }
    match text.strip_prefix(r"\\?\") {
        Some(rest) if matches!(rest.as_bytes(), [drive, b':', ..] if drive.is_ascii_alphabetic()) => {
            rest.to_string()
        }
        _ => text.into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_home_works_without_a_unix_home_variable() {
        assert_eq!(
            windows_home(Some(r"C:\Users\Ada".into()), None, None),
            Some(PathBuf::from(r"C:\Users\Ada"))
        );
        assert_eq!(
            windows_home(None, Some("H:".into()), Some(r"\Users\Ada".into())),
            Some(PathBuf::from(r"H:\Users\Ada"))
        );
        assert_eq!(windows_home(None, None, None), None);
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn linux_folders_follow_xdg_unless_an_earlier_version_made_one() {
        let home = crate::test_support::TempDir::new("linux-folders");
        let folder = |named: Option<&str>, home: Option<PathBuf>| {
            let named = |_: &str| named.map(PathBuf::from);
            let data = ("XDG_DATA_HOME", ".local/share");
            linux_app_folder_in(named, home, data, "Library/Application Support", "app")
        };
        let at_home = || Some(home.join(""));
        assert_eq!(folder(None, at_home()), Some(home.join(".local/share/app")));
        assert_eq!(folder(Some("/data"), at_home()), Some(PathBuf::from("/data/app")));
        for ignored in ["", "data"] {
            assert_eq!(folder(Some(ignored), at_home()), Some(home.join(".local/share/app")));
        }
        assert_eq!(folder(Some("/data"), None), Some(PathBuf::from("/data/app")));
        assert_eq!(folder(None, None), None);

        let earlier = home.join("Library/Application Support/app");
        std::fs::create_dir_all(&earlier).unwrap();
        assert_eq!(folder(None, at_home()), Some(earlier.clone()));
        assert_eq!(folder(Some("/data"), at_home()), Some(earlier));
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn a_used_linux_folder_stays_when_an_earlier_one_appears() {
        // Every combination of the two marks, the two earlier folders and the
        // two XDG variables.
        for case in 0..64 {
            let [lock, handover, old_data, old_cache, named_data, named_cache] =
                std::array::from_fn(|bit| case & (1 << bit) != 0);
            let home = crate::test_support::TempDir::new("linux-used-folder");
            let data = home.join(if named_data { "data/app" } else { ".local/share/app" });
            let cache = home.join(if named_cache { "cache/app" } else { ".cache/app" });
            std::fs::create_dir_all(&data).unwrap();
            for (there, mark) in
                [(lock, "shell-escape.lock"), (handover, "shell-escape-handover-app")]
            {
                if there {
                    std::fs::write(data.join(mark), "").unwrap();
                }
            }
            let earlier_data = home.join("Library/Application Support/app");
            let earlier_cache = home.join("Library/Caches/app");
            for (there, folder) in [(old_data, &earlier_data), (old_cache, &earlier_cache)] {
                if there {
                    std::fs::create_dir_all(folder).unwrap();
                }
            }
            let folder = |xdg: (&str, &str), earlier: &str| {
                let named = |variable: &str| match variable {
                    "XDG_DATA_HOME" if named_data => Some(home.join("data")),
                    "XDG_CACHE_HOME" if named_cache => Some(home.join("cache")),
                    _ => None,
                };
                linux_app_folder_in(named, Some(home.join("")), xdg, earlier, "app")
            };
            let used = lock || handover;
            assert_eq!(
                folder(("XDG_DATA_HOME", ".local/share"), "Library/Application Support"),
                Some(if old_data && !used { earlier_data.clone() } else { data.clone() }),
                "data, case {case}"
            );
            assert_eq!(
                folder(("XDG_CACHE_HOME", ".cache"), "Library/Caches"),
                Some(if old_cache && !used { earlier_cache.clone() } else { cache.clone() }),
                "cache, case {case}"
            );
        }
    }
    #[test]
    fn logs_redact_windows_native_slash_extended_and_escaped_paths() {
        for path in [
            r"C:\Users\Ada\paper.tex",
            "c:/users/ada/paper.tex",
            r"\\?\C:\Users\Ada\paper.tex",
            r"C:\\Users\\Ada\\paper.tex",
        ] {
            let redacted = redact_home(path, r"C:\Users\Ada");
            assert!(!redacted.to_lowercase().contains("ada"), "{redacted}");
            assert!(redacted.starts_with('~'), "{redacted}");
        }
        assert_eq!(redact_home("/home/ada/paper.tex", "/home/ada"), "~/paper.tex");
    }
    #[test]
    fn tex_paths_preserve_unc_shares() {
        assert_eq!(
            tex_path(std::path::Path::new(r"\\?\UNC\server\share\paper")),
            "//server/share/paper"
        );
        assert_eq!(tex_path(std::path::Path::new(r"\\?\C:\Users\Ada\paper")), "C:/Users/Ada/paper");
        assert_eq!(tex_path(std::path::Path::new(r"C:\x")), "C:/x");
        assert_eq!(tex_path(std::path::Path::new(r"\\server\share")), "//server/share");
        assert_eq!(tex_path(std::path::Path::new(r"\\.\COM1")), "//./COM1");
    }
    #[test]
    fn log_paths_drop_the_extended_length_prefix_only() {
        let log = |path: &str| log_path(std::path::Path::new(path));
        assert_eq!(log(r"\\?\C:\Users\Ada\paper"), r"C:\Users\Ada\paper");
        assert_eq!(log(r"\\?\UNC\server\share\paper"), r"\\server\share\paper");
        assert_eq!(log(r"C:\Users\Ada\paper"), r"C:\Users\Ada\paper");
        assert_eq!(log("/home/ada/paper"), "/home/ada/paper");
        let volume = r"\\?\Volume{0b1c2d3e-0000-0000-0000-000000000000}\paper";
        assert_eq!(log(volume), volume);
    }
}
