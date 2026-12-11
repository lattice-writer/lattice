//! The session file: where a client finds the running host without being
//! told its socket.
//!
//! The socket's name changes on every launch, so a client registered with it
//! goes stale at the next restart. The host writes this file beside the
//! socket, owner-only, every time it starts and removes it when it stops; the
//! bridge started with no argument reads it, so one registration (`claude mcp
//! add lattice -- lattice-mcp-bridge`) outlives restarts.
//!
//! The bridge binary includes this file by path rather than depending on the
//! app, so it uses nothing but std, `serde_json`, `libc` and `dirs`.

use std::{
    fs,
    io::Write as _,
    os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _},
    path::{Path, PathBuf},
};

use serde_json::{Value, json};

/// The file's name, in the `mcp` folder of the app's support folder.
pub const FILE_NAME: &str = "session.json";

/// The catalog the app saves at every launch for a bridge that finds Lattice
/// not running: the `initialize` result and the tool list.
pub const CATALOG_FILE: &str = "offline.json";

/// Where the catalog of the app whose support folder is `data` lives.
pub fn catalog_path_in(data: &Path) -> PathBuf {
    data.join("mcp").join(CATALOG_FILE)
}

/// Write the catalog, in one step so a bridge never reads half of it.
pub fn write_catalog(data: &Path, catalog: &Value) -> Result<(), String> {
    let path = catalog_path_in(data);
    let dir = path.parent().ok_or("The catalog has no folder.")?;
    fs::create_dir_all(dir).map_err(|error| format!("{dir:?}: {error}"))?;
    let staged = dir.join(format!("{CATALOG_FILE}.{}", std::process::id()));
    fs::write(&staged, catalog.to_string()).map_err(|error| format!("{staged:?}: {error}"))?;
    fs::rename(&staged, &path).map_err(|error| format!("{path:?}: {error}"))
}

/// The newest catalog any app saved.
pub fn find_catalog() -> Option<String> {
    let data = dirs::data_dir()?;
    FLAVOR_FOLDERS
        .iter()
        .filter_map(|folder| {
            let path = catalog_path_in(&data.join(folder));
            Some((fs::metadata(&path).ok()?.modified().ok()?, path))
        })
        .max_by_key(|(modified, _)| *modified)
        .and_then(|(_, path)| fs::read_to_string(path).ok())
}

/// Overrides where the bridge looks: the path of a session file.
pub const ENV_SESSION: &str = "LATTICE_MCP_SESSION";

/// The support folders the apps keep their sessions in: Lattice itself, and
/// Lattice Beta (`flavor.rs`). A bridge cannot know which app it is for, so
/// it takes whichever one is running.
pub const FLAVOR_FOLDERS: [&str; 2] = ["app.leo1oel.lattice", "lattice-gpui"];

/// What a client needs to connect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionFile {
    pub socket: PathBuf,
    pub token: String,
    /// The app's process, so a file a crash left behind is told from a live one.
    pub pid: u32,
}

/// Where the session file of the app whose support folder is `data` lives.
pub fn path_in(data: &Path) -> PathBuf {
    data.join("mcp").join(FILE_NAME)
}

/// Write the session file, readable by its owner alone, replacing any older
/// one in one step so a client never reads half of it.
pub fn write(data: &Path, session: &SessionFile) -> Result<(), String> {
    let path = path_in(data);
    let dir = path.parent().ok_or("The session file has no folder.")?;
    fs::create_dir_all(dir).map_err(|error| format!("{dir:?}: {error}"))?;
    let staged = dir.join(format!("{FILE_NAME}.{}", session.pid));
    let body = json!({
        "socket": session.socket.display().to_string(),
        "token": session.token,
        "pid": session.pid,
    });
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&staged)
        .map_err(|error| format!("{staged:?}: {error}"))?;
    file.write_all(body.to_string().as_bytes())
        .map_err(|error| format!("{staged:?}: {error}"))?;
    // `mode` above is masked by the umask and does not apply to a file that
    // already existed.
    fs::set_permissions(&staged, fs::Permissions::from_mode(0o600))
        .map_err(|error| format!("{staged:?}: {error}"))?;
    fs::rename(&staged, &path).map_err(|error| format!("{path:?}: {error}"))
}

/// Take the session file away, when it is `session`'s: a newer app's file is
/// not this one's to delete.
pub fn remove(data: &Path, session: &SessionFile) {
    let path = path_in(data);
    if read(&path).is_ok_and(|current| current == *session) {
        let _ = fs::remove_file(path);
    }
}

/// Read a session file.
pub fn read(path: &Path) -> Result<SessionFile, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("{path:?}: {error}"))?;
    let value: Value = serde_json::from_str(&text).map_err(|error| format!("{path:?}: {error}"))?;
    let field = |name: &str| value.get(name).and_then(Value::as_str).map(str::to_string);
    Ok(SessionFile {
        socket: PathBuf::from(field("socket").ok_or_else(|| format!("{path:?}: no socket"))?),
        token: field("token").ok_or_else(|| format!("{path:?}: no token"))?,
        pid: value
            .get("pid")
            .and_then(Value::as_u64)
            .and_then(|pid| u32::try_from(pid).ok())
            .ok_or_else(|| format!("{path:?}: no pid"))?,
    })
}

/// Whether a process is running, as `kill -0` tells it.
pub fn alive(pid: u32) -> bool {
    let Ok(pid) = i32::try_from(pid) else {
        return false;
    };
    // SAFETY: signal 0 only checks that the process exists.
    let result = unsafe { libc::kill(pid, 0) };
    // EPERM means the process exists and is another account's.
    result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// The session of the app running now, from `ENV_SESSION` when it is set,
/// else from the support folders of the apps. When both apps run, the one
/// that wrote its file last.
pub fn find() -> Result<SessionFile, String> {
    if let Some(path) = std::env::var_os(ENV_SESSION) {
        return read(Path::new(&path));
    }
    let data = dirs::data_dir().ok_or("This account has no support folder.")?;
    find_in(&FLAVOR_FOLDERS.map(|folder| data.join(folder)))
}

/// [`find`] over these support folders.
pub fn find_in(folders: &[PathBuf]) -> Result<SessionFile, String> {
    folders
        .iter()
        .filter_map(|folder| {
            let path = path_in(folder);
            let modified = fs::metadata(&path).ok()?.modified().ok()?;
            let session = read(&path).ok()?;
            (alive(session.pid) && session.socket.exists()).then_some((modified, session))
        })
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, session)| session)
        .ok_or_else(|| {
            "Lattice is not running with the MCP host on (Settings › Agent › MCP).".to_string()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(data: &Path, pid: u32) -> SessionFile {
        let socket = data.join("mcp").join("abc.sock");
        fs::create_dir_all(data.join("mcp")).unwrap();
        fs::write(&socket, "").unwrap();
        SessionFile {
            socket,
            token: "abc".into(),
            pid,
        }
    }

    // The registration must survive a restart: the file written by one run is
    // read back whole by the next client, and only its owner can read it.
    #[test]
    fn a_session_is_written_for_its_owner_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let written = session(dir.path(), std::process::id());
        write(dir.path(), &written).unwrap();
        let mode = fs::metadata(path_in(dir.path()))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(read(&path_in(dir.path())).unwrap(), written);
        assert_eq!(find_in(&[dir.path().to_path_buf()]).unwrap(), written);
    }

    #[test]
    fn a_file_a_crash_left_behind_is_not_a_running_host() {
        let dir = tempfile::tempdir().unwrap();
        // No process has the pid of a child that has been waited on.
        let mut child = std::process::Command::new("true").spawn().unwrap();
        let pid = child.id();
        child.wait().unwrap();
        write(dir.path(), &session(dir.path(), pid)).unwrap();
        assert!(find_in(&[dir.path().to_path_buf()]).is_err());
    }

    #[test]
    fn a_stopping_host_removes_only_its_own_file() {
        let dir = tempfile::tempdir().unwrap();
        let mine = session(dir.path(), std::process::id());
        write(dir.path(), &mine).unwrap();
        let newer = SessionFile {
            token: "def".into(),
            ..mine.clone()
        };
        remove(dir.path(), &newer);
        assert!(path_in(dir.path()).exists());
        remove(dir.path(), &mine);
        assert!(!path_in(dir.path()).exists());
    }

    #[test]
    fn the_newest_running_host_is_the_one_found() {
        let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        write(old.path(), &session(old.path(), std::process::id())).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let newest = session(new.path(), std::process::id());
        write(new.path(), &newest).unwrap();
        let found = find_in(&[old.path().to_path_buf(), new.path().to_path_buf()]).unwrap();
        assert_eq!(found, newest);
    }
}
