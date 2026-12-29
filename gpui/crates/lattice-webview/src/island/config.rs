//! What an island is made from: its page, bundle, theme and sandbox.

use gpui::{Hsla, SharedString};

use crate::{
    files::FileScope,
    protocol::{self, Bundle},
    theme::IslandTheme,
};

/// What an island is.
#[derive(Clone)]
pub struct IslandConfig {
    /// Its name, for logs and the scripted checks: `html-preview`.
    pub name: SharedString,
    /// The page, as a path in its bundle: `html-preview/index.html`.
    pub entry: SharedString,
    pub bundle: Bundle,
    /// The project its files come from, if it reads any.
    pub files: Option<FileScope>,
    /// The page's ground before it draws, so a reload never flashes white:
    /// read from the palette each time it is used, since an island outlives
    /// theme changes. A colour fixed when the island is made keeps the theme
    /// of that moment: switched to dark since, the window shows a white pane
    /// wherever the page is loading or has just been hidden.
    pub ground: Option<fn(&lattice_ui::Palette) -> Hsla>,
    /// Reveal the page as soon as its script reports ready, rather than when
    /// the owner calls [`Island::reveal`].
    pub reveal_on_ready: bool,
    /// How the page takes the host's theme.
    pub theme: IslandTheme,
    /// Whether the page is torn down after it has been hidden a while
    /// ([`HIBERNATE_AFTER`], or the owner's [`Island::set_hibernate_after`]).
    pub hibernates: bool,
    /// Keep one page of this entry built ahead of time in each window an
    /// island of it is built in, for the next one there to take
    /// ([`prewarm`]). Only for a page whose builder holds nothing of its
    /// owner: no Finder drops.
    pub prewarm: bool,
    /// Build the window's next spare a moment after every build of this
    /// island, for a page opened again and again (the Visual editor). Off for
    /// a page the owner prewarms itself at one moment ([`prewarm`]) and that
    /// should not keep a second WebContent process after it is taken.
    pub replenish: bool,
    /// Serve the page under an origin and policy of its own, for a page that
    /// is not Lattice's (a plugin's panel).
    pub sandbox: Option<Sandbox>,
    /// Script run in every frame of the page before the frame's own, for what
    /// the page cannot reach from outside: a frame of another origin.
    pub frame_script: Option<&'static str>,
    /// The page binds ⌘[ and ⌘] itself and gets them ahead of the app's Back
    /// and Forward (`page_brackets.rs`); the one it leaves alone
    /// comes back through its bridge (`keys.rs`), which it must therefore have.
    pub takes_brackets: bool,
}

/// What a page that is not Lattice's is served under.
#[derive(Clone, Debug)]
pub struct Sandbox {
    /// The host its URLs are under (`p-0123`): the page's origin, apart from
    /// every other island's and plugin's.
    pub host: String,
    /// The Content-Security-Policy of everything it loads.
    pub policy: String,
    /// Script run in the page before its own, after the bridge.
    pub script: std::sync::Arc<str>,
}

impl IslandConfig {
    /// The origin the page is served from.
    pub fn origin(&self) -> String {
        self.sandbox
            .as_ref()
            .map_or_else(protocol::origin, |sandbox| {
                protocol::origin_of_host(&sandbox.host)
            })
    }
}
