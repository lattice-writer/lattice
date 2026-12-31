//! Who wrote what the write entry put into a project's files, kept until
//! track changes reads the file and signs the change with it.
//!
//! The entry names the writer around its call ([`sign`]); every write made on
//! that thread meanwhile notes what the file held before and after
//! ([`noting`]). A write made any other way, by another program or on a thread
//! of its own, notes nothing and is signed by when it is seen.

use crate::project::{Author, LARGEST_TRACKED_FILE};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs;
use std::io::ErrorKind;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// How much is held for files nobody reads back; past it the oldest goes.
const HELD_BYTES: usize = 32 * 1024 * 1024;
const HELD_WRITES: usize = 512;

/// One signed write of a file. `before` is none where it was not there,
/// `after` where the write removed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signed {
    /// Its place among the noted writes, to compare with a [`mark`].
    pub at: u64,
    pub before: Option<String>,
    pub after: Option<String>,
    pub by: Author,
}

impl Signed {
    fn bytes(&self) -> usize {
        self.before.as_ref().map_or(0, String::len) + self.after.as_ref().map_or(0, String::len)
    }
}

thread_local! {
    static SIGNER: RefCell<Option<Author>> = const { RefCell::new(None) };
}

static HELD: Mutex<VecDeque<(PathBuf, Signed)>> = Mutex::new(VecDeque::new());
static NOTED: AtomicU64 = AtomicU64::new(0);

/// Every write noted by now is at or below this, so on disk for a read that
/// starts after the call.
pub fn mark() -> u64 {
    NOTED.load(Ordering::SeqCst)
}

fn held() -> MutexGuard<'static, VecDeque<(PathBuf, Signed)>> {
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Writes on this thread are [`sign`]'s author's until this is dropped.
#[must_use = "dropping it at once signs nothing"]
pub struct Signing {
    before: Option<Author>,
    /// The signer is this thread's, so this must be dropped on it.
    thread: PhantomData<*const ()>,
}

pub fn sign(by: Option<Author>) -> Signing {
    Signing { before: SIGNER.replace(by), thread: PhantomData }
}

impl Drop for Signing {
    fn drop(&mut self) {
        SIGNER.set(self.before.take());
    }
}

/// `path` under one spelling of its folder, whether or not it is still there.
fn key(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?;
    let mut gone = Vec::new();
    let mut folder = path.parent()?;
    loop {
        if let Ok(mut found) = folder.canonicalize() {
            found.extend(gone.iter().rev());
            found.push(name);
            return Some(found);
        }
        gone.push(folder.file_name()?);
        folder = folder.parent()?;
    }
}

/// Track changes has originals for some project that holds `path`.
fn tracked(path: &Path) -> bool {
    path.ancestors().skip(1).any(|folder| folder.join(".research/review").is_dir())
}

/// `None` where what `path` holds is not text tracking would read.
fn read(path: &Path) -> Option<Option<String>> {
    match fs::metadata(path) {
        Ok(found) if found.is_file() && found.len() <= LARGEST_TRACKED_FILE => {
            fs::read_to_string(path).ok().map(Some)
        }
        // A folder has no text, but its removal is still someone's.
        Ok(found) if found.is_dir() => Some(None),
        Ok(_) => None,
        Err(error) => (error.kind() == ErrorKind::NotFound).then_some(None),
    }
}

/// Make one `write` of `path`, noting it when someone is signing.
pub fn noting<T, E>(path: &Path, write: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
    let Some(by) = SIGNER.with_borrow(Clone::clone) else {
        return write();
    };
    let before = tracked(path).then(|| read(path)).flatten();
    let written = write()?;
    if let (Some(before), Some(key), Some(after)) = (before, key(path), read(path)) {
        let mut held = held();
        let at = NOTED.fetch_add(1, Ordering::SeqCst) + 1;
        held.push_back((key, Signed { at, before, after, by }));
        while held.len() > HELD_WRITES
            || held.iter().map(|(_, signed)| signed.bytes()).sum::<usize>() > HELD_BYTES
        {
            held.pop_front();
        }
    }
    Ok(written)
}

/// The signed writes of `path` not read yet that the reader saw, by `saw`,
/// oldest first; with `removed`, of the folders holding it too that were
/// removed whole.
pub fn take(path: &Path, removed: bool, saw: impl Fn(&Signed) -> bool) -> Vec<Signed> {
    // Most reads follow no signed write, and need not ask the disk.
    if held().is_empty() {
        return Vec::new();
    }
    let Some(key) = key(path) else {
        return Vec::new();
    };
    let mut taken = Vec::new();
    held().retain(|(written, signed)| {
        let same = *written == key && saw(signed);
        if same {
            taken.push(signed.clone());
        } else if removed && signed.after.is_none() && key.starts_with(written) {
            // Kept for the folder's other files.
            taken.push(signed.clone());
        }
        !same
    });
    taken
}

/// Forget what was noted under `root`: tracking starts over there.
pub fn clear(root: &Path) {
    let Ok(root) = root.canonicalize() else {
        return;
    };
    held().retain(|(path, _)| !path.starts_with(&root));
}
