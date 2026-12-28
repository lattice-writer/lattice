use std::{
    os::unix::fs::PermissionsExt as _,
    sync::TryLockError,
    time::{Duration, Instant},
};

use lattice_core::latex::{TypesetFile, TypesetMark};

use super::*;

/// A helper script in `dir` that runs `body` after its shebang.
fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn compile(binary: &Path, root: &Path) -> BuildResult {
    build(binary, root, "main.typ", &HashMap::new(), false).map_or_else(
        |failure| Reply::failed(failure.message).into_build(root, "main.typ", false),
        |(result, _)| result,
    )
}

/// The helper is one per process: its tests take turns.
static HELPER: Mutex<()> = Mutex::new(());

/// A helper that never says hello, or that takes a compile and never
/// answers, is killed at its deadline instead of holding every later build;
/// and `stop` kills a helper mid-compile without waiting for the compile.
#[test]
fn a_hung_helper_is_killed_and_stop_never_waits() {
    let _turn = HELPER.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = tempfile::tempdir().unwrap();
    let hello = format!(
        "echo '{}'",
        serde_json::to_string(&Hello {
            protocol: PROTOCOL,
            version: "test".into()
        })
        .unwrap()
    );
    let silent = script(dir.path(), "silent", "exec sleep 600");
    let hanging = script(dir.path(), "hanging", &format!("{hello}\nexec sleep 600"));

    let started = Instant::now();
    let result = compile(&silent, dir.path());
    assert!(!result.success);
    assert!(
        result.log.contains("did not start: no hello"),
        "{}",
        result.log
    );
    // The hello's deadline, and no second start: it already had its chance.
    assert!(
        started.elapsed() < HELLO_DEADLINE * 2,
        "{:?}",
        started.elapsed()
    );

    let started = Instant::now();
    let result = compile(&hanging, dir.path());
    assert!(!result.success);
    assert!(result.log.contains("stopped responding"), "{}", result.log);
    assert!(
        started.elapsed() < REPLY_DEADLINE + HELLO_DEADLINE,
        "{:?}",
        started.elapsed()
    );

    let root = dir.path().to_path_buf();
    let binary = hanging.clone();
    let compiling = std::thread::spawn(move || compile(&binary, &root));
    std::thread::sleep(Duration::from_millis(300));
    let stopping = Instant::now();
    stop();
    assert!(
        stopping.elapsed() < Duration::from_millis(500),
        "stop waited {:?}",
        stopping.elapsed()
    );
    let result = compiling.join().unwrap();
    assert!(!result.success);
    assert!(result.log.contains("stopped"), "{}", result.log);
    assert!(RUNNING.lock().unwrap().is_none());

    // A stop while the helper is still starting (before its hello) kills it
    // too, and the compile does not start another.
    let root = dir.path().to_path_buf();
    let compiling = std::thread::spawn(move || compile(&silent, &root));
    std::thread::sleep(Duration::from_millis(300));
    let stopping = Instant::now();
    stop();
    let result = compiling.join().unwrap();
    assert!(
        stopping.elapsed() < Duration::from_millis(500),
        "stop and the compile took {:?}",
        stopping.elapsed()
    );
    assert!(!result.success);
    assert!(result.log.contains("did not start"), "{}", result.log);

    // The released helper speaks protocol 2, from before the scroll table: it
    // is outdated, for compiles and jumps alike, and the caller downloads this version's helper again.
    let old = script(
        dir.path(),
        "old",
        &format!(
            "echo '{}'\nexec sleep 600",
            serde_json::to_string(&Hello {
                protocol: 2,
                version: "0.40.1".into()
            })
            .unwrap()
        ),
    );
    let failure = build(&old, dir.path(), "main.typ", &HashMap::new(), false).unwrap_err();
    assert!(failure.outdated, "{failure:?}");
    assert!(
        failure.message.contains("out of date"),
        "{}",
        failure.message
    );
    let failure = jump_from_click(
        &old,
        ClickJump {
            root: dir.path().to_path_buf(),
            document: "main.typ".into(),
            page: 1,
            ..ClickJump::default()
        },
    )
    .unwrap_err();
    assert!(failure.outdated, "{failure:?}");

    // An answer the app cannot read is a failed jump with its reason, after
    // one fresh start, never a hang or a jump to nowhere.
    let garbled = script(
        dir.path(),
        "garbled",
        &format!("{hello}\nread line\necho 'not a jump'\nexec sleep 600"),
    );
    let failure = jump_from_cursor(
        &garbled,
        CursorJump {
            root: dir.path().to_path_buf(),
            document: "main.typ".into(),
            path: "main.typ".into(),
            line: 1,
            column: 1,
            ..CursorJump::default()
        },
    )
    .unwrap_err();
    assert!(
        !failure.outdated && !failure.message.is_empty(),
        "{failure:?}"
    );
}

/// The approved plan's rule that a table answers only for the PDF its compile
/// wrote: the helper keeps one document, so it stays held, against another
/// window's compile, until this one's table is read.
#[test]
fn the_helper_is_held_from_a_compile_until_its_table_is_read() {
    let _turn = HELPER.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = tempfile::tempdir().unwrap();
    let file = TypesetFile {
        path: "main.typ".into(),
        text: "Text.\n".into(),
        includes: Vec::new(),
    };
    // A line set at one spot has no width to scroll by.
    let marks = [72.0, 96.0].map(|x| TypesetMark {
        file: 0,
        line: 1,
        page: 1,
        x,
        y: 96.0,
    });
    let table = ScrollMap::typeset(&[file], 0, &marks, 1).unwrap();
    let hello = serde_json::to_string(&Hello {
        protocol: PROTOCOL,
        version: "test".into(),
    })
    .unwrap();
    let reply = serde_json::to_string(&Reply {
        success: true,
        has_pdf: true,
        ..Reply::default()
    })
    .unwrap();
    let answer = serde_json::to_string(&TableAnswer::To(table.clone())).unwrap();
    // It exits once it has answered: a failed assertion skips `stop`, and must
    // leave no helper running.
    // `printf`, as `sh`'s `echo` would turn the table's `\n` into line breaks.
    let helper = script(
        dir.path(),
        "tabled",
        &format!("echo '{hello}'\nread line\necho '{reply}'\nread line\nprintf '%s\\n' '{answer}'"),
    );

    let mut held = false;
    let (result, read) = build_between(
        &helper,
        dir.path(),
        "main.typ",
        &HashMap::new(),
        false,
        || held = matches!(RUNNING.try_lock(), Err(TryLockError::WouldBlock)),
    )
    .unwrap();
    assert!(
        held,
        "the helper was free between the compile and its table"
    );
    assert!(result.success);
    assert_eq!(read, Some(table));
    stop();
}
