//! Whether this launch opens on the welcome writing, and which one.
//!
//! The rule is one pure function, [`State::launch`], over what the app
//! remembers (the version it last ran, a welcome it showed but the writer has
//! not left yet), whether this is its first launch in place of the classic
//! Tauri app, which releases' notes carry a `welcome` flag, and whether the
//! run is scripted:
//!
//! - a scripted run never shows it;
//! - a first launch on a new install shows the new-user page;
//! - an update shows the updated page when a release it passes over (the
//!   one running included) is flagged; an update to an unflagged release
//!   keeps the single "Updated" notice;
//! - the same version again, or an older one, shows nothing;
//! - a welcome that was shown but not yet seen shows again until it is.
//!
//! A welcome counts as seen when its lettering has finished writing and the
//! writer then leaves the page (`Welcome`'s drop, `mark_seen`). So a version
//! shows it at most once: the check at the end of this file walks every
//! launch history of up to six launches over four versions.

use std::{
    cmp::Ordering,
    path::{Path, PathBuf},
    sync::Mutex,
};

use gpui::{App, Global};

use crate::help::whats_new::{RUNNING_VERSION, compare_versions, flagged_versions};

/// Which page the welcome shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// A new install: the lede and a link into the guided tutorial.
    NewUser,
    /// An update (or the first launch after the classic app): the "Updated
    /// to Lattice" chip opening What's new, then the recent projects.
    Updated,
}

/// A welcome owed to the writer: the variant, and the version it was
/// decided on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub variant: Variant,
    pub version: String,
}

impl Pending {
    fn parse(text: &str) -> Option<Self> {
        let (variant, version) = text.trim().split_once(' ')?;
        let variant = match variant {
            "new" => Variant::NewUser,
            "updated" => Variant::Updated,
            _ => return None,
        };
        (!version.trim().is_empty()).then(|| Self {
            variant,
            version: version.trim().to_string(),
        })
    }

    fn text(&self) -> String {
        let variant = match self.variant {
            Variant::NewUser => "new",
            Variant::Updated => "updated",
        };
        format!("{variant} {}", self.version)
    }
}

/// What the app remembers between launches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// The version the previous launch ran (`last-run-version`).
    pub last_run: Option<String>,
    pub pending: Option<Pending>,
    /// The newest version whose welcome was seen through
    /// (`welcome-seen-version`): an update never shows a release's welcome
    /// twice, even after a downgrade and the same update again.
    pub welcomed: Option<String>,
}

/// What a launch knows besides the state.
pub struct Launch<'a> {
    pub running: &'a str,
    /// The first launch in place of the classic Tauri app: an update with no
    /// version on record.
    pub replaced_classic: bool,
    /// The versions whose release notes carry the `welcome` flag.
    pub flagged: &'a [&'a str],
    pub scripted: bool,
}

impl State {
    /// This launch: the welcome it shows, if any, and the state after it.
    /// The last-run version moves to `running` as the update notice moves
    /// it (`whats_new::take_updated_from`), and a welcome shown stays
    /// pending until [`State::seen`].
    pub fn launch(&mut self, launch: &Launch) -> Option<Pending> {
        if launch.scripted {
            return None;
        }
        let owed = self.owed(launch);
        self.last_run = Some(launch.running.to_string());
        self.pending = owed.clone();
        owed
    }

    fn owed(&self, launch: &Launch) -> Option<Pending> {
        let running = launch.running;
        if let Some(pending) = &self.pending {
            // Written by a newer version than this one: a downgrade.
            return (compare_versions(&pending.version, running) != Ordering::Greater)
                .then(|| pending.clone());
        }
        let flagged_between = |after: Option<&str>| {
            launch.flagged.iter().any(|version| {
                compare_versions(version, running).is_le()
                    && [after, self.welcomed.as_deref()]
                        .into_iter()
                        .flatten()
                        .all(|after| compare_versions(version, after).is_gt())
            })
        };
        let update = |flagged: bool| {
            flagged.then(|| Pending {
                variant: Variant::Updated,
                version: running.to_string(),
            })
        };
        match self.last_run.as_deref() {
            None if launch.replaced_classic => update(flagged_between(None)),
            None if self.welcomed.is_some() => None,
            None => Some(Pending {
                variant: Variant::NewUser,
                version: running.to_string(),
            }),
            Some(previous) if compare_versions(running, previous).is_gt() => {
                update(flagged_between(Some(previous)))
            }
            Some(_) => None,
        }
    }

    /// The writer saw the welcome through and left the page.
    pub fn seen(&mut self) {
        if let Some(pending) = self.pending.take()
            && self
                .welcomed
                .as_deref()
                .is_none_or(|welcomed| compare_versions(&pending.version, welcomed).is_gt())
        {
            self.welcomed = Some(pending.version);
        }
    }
}

const PENDING_FILE: &str = "welcome-pending";
const SEEN_FILE: &str = "welcome-seen-version";

fn read_state(folder: &Path) -> State {
    State {
        last_run: std::fs::read_to_string(folder.join("last-run-version"))
            .ok()
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty()),
        pending: std::fs::read_to_string(folder.join(PENDING_FILE))
            .ok()
            .and_then(|text| Pending::parse(&text)),
        welcomed: std::fs::read_to_string(folder.join(SEEN_FILE))
            .ok()
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty()),
    }
}

/// The welcome a launch owes, from the state folder, which is kept as the
/// launch leaves it (the pending welcome only: `last-run-version` is the
/// update notice's). Call before the notice moves `last-run-version`.
pub fn decide(state_dir: Option<&Path>, replaced_classic: bool, scripted: bool) -> Option<Pending> {
    let flagged = flagged_versions();
    let flagged: Vec<&str> = flagged.iter().map(String::as_str).collect();
    // Without a folder nothing is remembered, so nothing is owed.
    decide_in(
        state_dir?,
        &Launch {
            running: RUNNING_VERSION,
            replaced_classic,
            flagged: &flagged,
            scripted,
        },
    )
}

/// [`decide`] for a given launch, reading and keeping `folder`.
#[allow(clippy::disallowed_methods, reason = "app state, not a project file")]
pub fn decide_in(folder: &Path, launch: &Launch) -> Option<Pending> {
    let mut state = read_state(folder);
    let owed = state.launch(launch);
    if launch.scripted {
        return None;
    }
    std::fs::create_dir_all(folder).ok();
    match &owed {
        Some(pending) => std::fs::write(folder.join(PENDING_FILE), pending.text()).ok(),
        None => std::fs::remove_file(folder.join(PENDING_FILE)).ok(),
    };
    owed
}

/// The writer saw the welcome of `version` through and left the page.
#[allow(clippy::disallowed_methods, reason = "app state, not a project file")]
pub fn mark_seen(state_dir: &Path, version: &str) {
    let mut state = read_state(state_dir);
    state.pending = Some(Pending {
        variant: Variant::NewUser,
        version: version.to_string(),
    });
    state.seen();
    if let Some(welcomed) = &state.welcomed {
        std::fs::write(state_dir.join(SEEN_FILE), welcomed).ok();
    }
    std::fs::remove_file(state_dir.join(PENDING_FILE)).ok();
}

/// The welcome this launch owes, until the first window takes it: one
/// window shows it.
struct Owed(Mutex<Option<Owing>>);

/// A welcome a window owes the writer: its variant, the version it was
/// decided on and the state folder that records it seen.
#[derive(Clone, Debug)]
pub struct Owing {
    pub variant: Variant,
    pub version: String,
    pub state_dir: Option<PathBuf>,
}

impl Global for Owed {}

pub fn install(state_dir: Option<PathBuf>, replaced_classic: bool, scripted: bool, cx: &mut App) {
    let owed = decide(state_dir.as_deref(), replaced_classic, scripted).map(|pending| Owing {
        variant: pending.variant,
        version: pending.version,
        state_dir,
    });
    cx.set_global(Owed(Mutex::new(owed)));
}

/// Whether this launch still owes a welcome (the update notice stays quiet
/// when it does).
pub fn is_owed(cx: &App) -> bool {
    cx.try_global::<Owed>()
        .is_some_and(|owed| owed.0.lock().is_ok_and(|owed| owed.is_some()))
}

/// The first window to launch takes the welcome; later windows find none.
pub fn take(cx: &App) -> Option<Owing> {
    cx.try_global::<Owed>()?.0.lock().ok()?.take()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(state: &mut State, running: &str, flagged: &[&str]) -> Option<Pending> {
        state.launch(&Launch {
            running,
            replaced_classic: false,
            flagged,
            scripted: false,
        })
    }

    #[test]
    fn a_new_install_gets_the_new_user_page_once_seen() {
        let mut state = State::default();
        let first = run(&mut state, "0.30.0", &["0.30.0"]).unwrap();
        assert_eq!(first.variant, Variant::NewUser);
        state.seen();
        assert_eq!(run(&mut state, "0.30.0", &["0.30.0"]), None);
    }

    #[test]
    fn an_update_from_0_20_14_to_a_flagged_release_gets_the_updated_page() {
        let mut state = State {
            last_run: Some("0.20.14".into()),
            ..State::default()
        };
        let shown = run(&mut state, "0.30.0", &["0.30.0"]).unwrap();
        assert_eq!(shown.variant, Variant::Updated);
    }

    #[test]
    fn a_patch_update_to_an_unflagged_release_shows_only_the_notice() {
        let mut state = State {
            last_run: Some("0.30.0".into()),
            ..State::default()
        };
        assert_eq!(run(&mut state, "0.30.1", &["0.30.0"]), None);
    }

    #[test]
    fn skipping_past_a_flagged_release_still_shows_it() {
        let mut state = State {
            last_run: Some("0.20.14".into()),
            ..State::default()
        };
        assert!(run(&mut state, "0.30.1", &["0.30.0"]).is_some());
    }

    #[test]
    fn the_classic_app_replaced_gets_the_updated_page() {
        let mut state = State::default();
        let shown = state.launch(&Launch {
            running: "0.30.0",
            replaced_classic: true,
            flagged: &["0.30.0"],
            scripted: false,
        });
        assert_eq!(shown.unwrap().variant, Variant::Updated);
    }

    #[test]
    fn a_downgrade_and_a_scripted_run_show_nothing() {
        let mut state = State {
            last_run: Some("0.30.1".into()),
            ..State::default()
        };
        assert_eq!(run(&mut state, "0.30.0", &["0.30.0"]), None);
        let mut fresh = State::default();
        let scripted = fresh.launch(&Launch {
            running: "0.30.0",
            replaced_classic: false,
            flagged: &["0.30.0"],
            scripted: true,
        });
        assert_eq!(scripted, None);
        assert_eq!(fresh, State::default());
    }

    #[test]
    fn a_welcome_left_unseen_shows_again_and_the_pending_file_round_trips() {
        let mut state = State::default();
        let first = run(&mut state, "0.30.0", &[]).unwrap();
        assert_eq!(Pending::parse(&first.text()), Some(first.clone()));
        assert_eq!(run(&mut state, "0.30.0", &[]), Some(first));
    }

    /// Every launch history of up to six launches over four versions, each
    /// launch's welcome seen through or abandoned, the first launch a new
    /// install or the classic app's replacement, with and without the
    /// release flagged: a version's welcome is seen at most once, and no
    /// launch on the version last run or an older one shows anything that was
    /// not owed from before.
    #[test]
    fn each_version_is_seen_at_most_once_in_every_launch_history() {
        const VERSIONS: [&str; 4] = ["0.20.14", "0.30.0", "0.30.1", "0.31.0"];
        for flagged in [&[][..], &["0.30.0"][..], &["0.30.0", "0.31.0"][..]] {
            for classic in [false, true] {
                // Each step: a version index and whether the page was seen.
                let steps = VERSIONS.len() * 2;
                for length in 1..=6u32 {
                    for code in 0..steps.pow(length) {
                        let mut state = State::default();
                        let mut seen: std::collections::BTreeMap<String, u32> = Default::default();
                        let mut rest = code;
                        for step in 0..length {
                            let (version, seen_through) =
                                (VERSIONS[(rest % steps) / 2], rest % 2 == 1);
                            rest /= steps;
                            let before = state.clone();
                            let shown = state.launch(&Launch {
                                running: version,
                                replaced_classic: classic && step == 0,
                                flagged,
                                scripted: false,
                            });
                            if before.pending.is_none()
                                && before
                                    .last_run
                                    .as_deref()
                                    .is_some_and(|last| compare_versions(version, last).is_le())
                            {
                                assert_eq!(shown, None, "{before:?} then {version}");
                            }
                            if let Some(pending) = shown
                                && seen_through
                            {
                                state.seen();
                                *seen.entry(pending.version.clone()).or_default() += 1;
                            }
                        }
                        for (key, count) in seen {
                            assert!(count <= 1, "{key:?} seen {count} times, history {code}");
                        }
                    }
                }
            }
        }
    }
}
