//! The one entry for changing a file's text or the files of a project.
//!
//! Every write names its [`Writer`]. A command of the writer's is refused while
//! a file it would change is being drafted or is read-only; the other writers
//! are not asked. The buffer and disk calls that change something live in
//! [`buffer`] and [`disk`] and take what this module hands out, and
//! `gpui/crates/clippy.toml` refuses those calls anywhere else.

pub mod buffer;
pub mod disk;

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{App, Entity, EntityId, Global};
use language::Buffer;
use lattice_core::{
    export::{self, Format},
    project::Author,
    signed_writes::{self, Signing},
};

use crate::draft::Drafts;

/// Who is changing the text. It travels with the permission to write, and track
/// changes signs what a [`Permit`] writes with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Writer {
    /// A command of the person writing: the only one a draft or a read-only
    /// file stops.
    You,
    Agent,
    Collaborator,
    /// The file changed outside the app and the buffer follows it.
    Disk,
    /// Text an editor already holds going to its file or into a second view
    /// of it. Refusing this would lose written text.
    Kept,
}

impl Writer {
    fn asks(self) -> bool {
        self == Writer::You
    }
}

/// What of a project may not be written just now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ReadOnly {
    #[default]
    No,
    /// A repair is running, or the shared project has not named a role yet.
    All,
    /// A viewer's role: these documents.
    Files(Vec<PathBuf>),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    Drafted(PathBuf),
    ReadOnly(PathBuf),
}

impl Refusal {
    pub fn message(&self) -> String {
        let (Refusal::Drafted(path) | Refusal::ReadOnly(path)) = self;
        let file = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        match self {
            Refusal::Drafted(_) => lattice_i18n::t!(
                "{file} is being drafted. Try again when the draft ends.",
                file = file
            ),
            Refusal::ReadOnly(_) => lattice_i18n::t!("{file} is read-only here.", file = file),
        }
        .to_string()
    }
}

/// Whether `writer` may run a command in `project` that changes the files
/// `touches` accepts, with `drafted` being written and `read_only` held. A
/// drafted file the command reaches is named before a read-only one. A command
/// that `adds` only files that are not there yet runs in a project held whole,
/// where nothing already there may change.
pub fn decide<'a>(
    writer: Writer,
    drafted: impl IntoIterator<Item = &'a Path>,
    read_only: &ReadOnly,
    adds: bool,
    project: &Path,
    touches: &dyn Fn(&Path) -> bool,
) -> Result<(), Refusal> {
    if !writer.asks() {
        return Ok(());
    }
    if let Some(file) = drafted.into_iter().find(|file| touches(file)) {
        return Err(Refusal::Drafted(file.to_path_buf()));
    }
    match read_only {
        ReadOnly::No => Ok(()),
        ReadOnly::All if adds => Ok(()),
        ReadOnly::All => Err(Refusal::ReadOnly(project.to_path_buf())),
        ReadOnly::Files(files) => match files.iter().find(|file| touches(file)) {
            Some(file) => Err(Refusal::ReadOnly(file.clone())),
            None => Ok(()),
        },
    }
}

/// Whether two paths name one file. By the disk's own identity where both
/// exist, because a Mac or Windows disk opens `Intro.tex` for `intro.tex`.
pub fn same_file(a: &Path, b: &Path) -> bool {
    a == b || identity(a).is_some_and(|first| identity(b) == Some(first))
}

/// Whether `file` is `path` or lies inside it.
pub fn within(file: &Path, path: &Path) -> bool {
    file.ancestors().any(|ancestor| same_file(ancestor, path))
}

#[cfg(unix)]
fn identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt as _;
    let metadata = std::fs::metadata(path).ok()?;
    Some((metadata.dev(), metadata.ino()))
}

#[cfg(not(unix))]
fn identity(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path).ok()
}

/// What `show_editable` last said may not be written.
#[derive(Default)]
struct Held {
    buffers: HashSet<EntityId>,
    projects: HashMap<PathBuf, ReadOnly>,
}

impl Global for Held {}

/// The file behind `buffer` is, or is no longer, read-only.
pub fn set_held(buffer: EntityId, held: bool, cx: &mut App) {
    let buffers = &mut cx.default_global::<Held>().buffers;
    if held {
        buffers.insert(buffer);
    } else {
        buffers.remove(&buffer);
    }
}

pub fn set_read_only(project: PathBuf, read_only: ReadOnly, cx: &mut App) {
    cx.default_global::<Held>()
        .projects
        .insert(project, read_only);
}

/// Leave to change files on disk. It is `Send`, so a command takes it on the
/// main thread and writes with it from any other; every write asks again for
/// a draft that started in between.
#[derive(Clone)]
pub struct Permit {
    writer: Writer,
    command: Option<Command>,
    /// The MCP client writing, by the name it gave.
    client: Option<Arc<str>>,
}

#[derive(Clone)]
struct Command {
    drafts: Drafts,
    touches: Arc<dyn Fn(&Path) -> bool + Send + Sync>,
}

/// Leave for a command of the writer's in `project` that changes the files
/// `touches` accepts.
pub fn permit(
    project: &Path,
    touches: impl Fn(&Path) -> bool + Send + Sync + 'static,
    cx: &mut App,
) -> Result<Permit, Refusal> {
    let touches = Arc::new(touches);
    let changes = touches.clone();
    grant(project, touches, &*changes, false, cx)
}

/// [`permit`] for a command that only adds files that are not there yet.
pub fn permit_new(
    project: &Path,
    touches: impl Fn(&Path) -> bool + Send + Sync + 'static,
    cx: &mut App,
) -> Result<Permit, Refusal> {
    let touches = Arc::new(touches);
    let changes = touches.clone();
    grant(project, touches, &*changes, true, cx)
}

/// [`permit`] where the two limits reach differently: `rewrites` names the
/// drafted files whose text the command would change, `changes` everything it
/// writes, moves or removes, which read-only keeps as it is. A rename takes a
/// draft along; a replace over the project passes over one.
pub fn permit_for(
    project: &Path,
    rewrites: impl Fn(&Path) -> bool + Send + Sync + 'static,
    changes: impl Fn(&Path) -> bool,
    cx: &mut App,
) -> Result<Permit, Refusal> {
    grant(project, Arc::new(rewrites), &changes, false, cx)
}

fn grant(
    project: &Path,
    rewrites: Arc<dyn Fn(&Path) -> bool + Send + Sync>,
    changes: &dyn Fn(&Path) -> bool,
    adds: bool,
    cx: &mut App,
) -> Result<Permit, Refusal> {
    let drafts = crate::draft::drafts(cx);
    let drafted = drafts.files();
    decide(
        Writer::You,
        drafted
            .iter()
            .map(PathBuf::as_path)
            .filter(|file| rewrites(file)),
        &read_only(project, cx),
        adds,
        project,
        changes,
    )?;
    Ok(Permit {
        writer: Writer::You,
        command: Some(Command {
            drafts,
            touches: rewrites,
        }),
        client: None,
    })
}

/// Leave to write a copy where the writer chose: a project's limits apply
/// when that is inside it, else only a draft of that very file.
pub fn permit_copy(destination: &Path, cx: &mut App) -> Result<Permit, Refusal> {
    let project = cx
        .try_global::<Held>()
        .and_then(|held| {
            held.projects
                .keys()
                .find(|project| within(destination, project))
                .cloned()
        })
        .unwrap_or_else(|| destination.to_path_buf());
    permit_files(&project, vec![destination.to_path_buf()], cx)
}

/// [`permit_copy`] for a file of `format` saved at `chosen`, with the name it
/// lands in: asked of a name without its extension, a file already there
/// under the full one would not be seen.
pub fn permit_export(
    chosen: &Path,
    format: &Format,
    cx: &mut App,
) -> Result<(Permit, PathBuf), String> {
    permit_named(export::destination(chosen, format)?, cx)
}

/// [`permit_export`] for a copy of a text file.
pub fn permit_text_copy(chosen: &Path, cx: &mut App) -> Result<(Permit, PathBuf), String> {
    permit_named(export::text_copy_destination(chosen)?, cx)
}

fn permit_named(destination: PathBuf, cx: &mut App) -> Result<(Permit, PathBuf), String> {
    let permit = permit_copy(&destination, cx).map_err(|refusal| refusal.message())?;
    Ok((permit, destination))
}

/// [`permit`] for a command that writes `files`, a folder with all it holds.
/// While none of them is there, it only adds.
pub fn permit_files(project: &Path, files: Vec<PathBuf>, cx: &mut App) -> Result<Permit, Refusal> {
    let adds = !files.iter().any(|file| file.exists());
    let touches = move |other: &Path| files.iter().any(|file| within(other, file));
    if adds {
        permit_new(project, touches, cx)
    } else {
        permit(project, touches, cx)
    }
}

fn read_only(project: &Path, cx: &App) -> ReadOnly {
    cx.try_global::<Held>()
        .and_then(|held| held.projects.get(project).cloned())
        .unwrap_or_default()
}

impl Permit {
    pub fn agent() -> Self {
        Self {
            writer: Writer::Agent,
            command: None,
            client: None,
        }
    }

    /// An agent reaching the app over MCP, which keeps its own name.
    pub fn client(name: &str) -> Self {
        Self {
            client: Some(name.into()),
            ..Self::agent()
        }
    }

    pub fn kept() -> Self {
        Self {
            writer: Writer::Kept,
            command: None,
            client: None,
        }
    }

    pub fn writer(&self) -> Writer {
        self.writer
    }

    /// Whom history names for this permit's writes. Text that is only kept is
    /// nobody's new change.
    fn author(&self) -> Option<Author> {
        match self.writer {
            Writer::You => Some(Author::You),
            Writer::Agent => Some(match &self.client {
                Some(name) => Author::Client(name.to_string()),
                None => Author::Agent,
            }),
            Writer::Collaborator | Writer::Disk | Writer::Kept => None,
        }
    }

    /// Ask again as the write starts, for the command's own reach and for the
    /// `targets` the call names. Writes on this thread are signed as this
    /// permit's while the answer is held.
    fn check(&self, targets: &[&Path]) -> Result<Signing, String> {
        if let Some(command) = &self.command
            && let Some(file) = first_reached(command.drafts.files(), &*command.touches, targets)
        {
            return Err(Refusal::Drafted(file).message());
        }
        Ok(signed_writes::sign(self.author()))
    }

    /// [`Permit::check`] for a write over `project` that skips the `skipped`
    /// files: a draft that started since is in neither.
    fn check_skipping(&self, project: &Path, skipped: &[String]) -> Result<Signing, String> {
        if let Some(command) = &self.command
            && let Some(file) = first_unskipped(command.drafts.files(), project, skipped)
        {
            return Err(Refusal::Drafted(file).message());
        }
        Ok(signed_writes::sign(self.author()))
    }
}

/// The drafted file a write would reach, by the command's `touches` or by one
/// of the `targets` it names.
fn first_reached(
    drafted: Vec<PathBuf>,
    touches: &dyn Fn(&Path) -> bool,
    targets: &[&Path],
) -> Option<PathBuf> {
    drafted
        .into_iter()
        .find(|file| touches(file) || targets.iter().any(|target| within(file, target)))
}

/// The drafted file of `project` that a write skipping `skipped` would not skip.
fn first_unskipped(drafted: Vec<PathBuf>, project: &Path, skipped: &[String]) -> Option<PathBuf> {
    drafted.into_iter().find(|file| {
        within(file, project)
            && !skipped
                .iter()
                .any(|relative| same_file(file, &project.join(relative)))
    })
}

/// Leave to change a buffer. Held only across one synchronous call.
pub struct Pass(());

/// `None` when `writer` may not change `buffer` now.
pub fn pass(writer: Writer, buffer: &Entity<Buffer>, cx: &App) -> Option<Pass> {
    allows(writer, buffer, cx).then_some(Pass(()))
}

pub fn allows(writer: Writer, buffer: &Entity<Buffer>, cx: &App) -> bool {
    let held = cx
        .try_global::<Held>()
        .is_some_and(|held| held.buffers.contains(&buffer.entity_id()));
    buffer_open(writer, crate::draft::locked(buffer, cx), held)
}

/// [`allows`], apart from where it looks the two facts up.
fn buffer_open(writer: Writer, drafted: bool, held: bool) -> bool {
    !writer.asks() || (!drafted && !held)
}

#[cfg(test)]
mod tests;
