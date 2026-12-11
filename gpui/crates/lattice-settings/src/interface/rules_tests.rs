//! The two rules that must hold in every case, and the earlier choices a
//! writer made, checked against the real model with a fixed seed.
//!
//! Intent: the task's own rules. A change followed by its undo restores the
//! config file byte for byte; for every config, the ways back (Settings,
//! the palette, Reset interface) are never hidden.

use super::*;
use crate::{Choice as _, TitlebarTool};

/// A small deterministic generator, so the cases are the same every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn hideable_ids() -> Vec<&'static str> {
    ANCHORS
        .iter()
        .filter(|anchor| anchor.may_hide)
        .map(|anchor| anchor.id)
        .collect()
}

fn random_edit(rng: &mut Rng) -> (String, Setting) {
    let ids = hideable_ids();
    if rng.below(3) == 0 {
        let region = REGIONS[rng.below(REGIONS.len())];
        let side = |rng: &mut Rng| (rng.below(2) == 0).then(|| (rng.next() & 0xFF_FFFF) as u32);
        let color = RegionColor {
            light: side(rng),
            dark: side(rng),
        };
        (color_target(region), Setting::Color(color))
    } else {
        let id = ids[rng.below(ids.len())];
        (hide_target(id), Setting::Hidden(rng.below(2) == 0))
    }
}

fn random_interface(rng: &mut Rng) -> Interface {
    let mut interface = Interface::default();
    for _ in 0..rng.below(8) {
        let edit = random_edit(rng);
        interface.apply(Actor::Settings, 1, &[edit]);
    }
    interface
}

#[test]
fn a_change_then_its_undo_restores_the_config_file_byte_for_byte() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut changed = 0;
    for case in 0..2000 {
        let mut interface = random_interface(&mut rng);
        // Some cases start from a file written by hand: not this layout.
        if case % 5 == 0 {
            let text = "{ \"hidden\": [\"status.words\"],\n  \"schema\": 1 }".to_string();
            interface.config = InterfaceConfig::parse(&text).unwrap();
            interface.raw = Some(text);
        }
        let (config, raw, tools) = (
            interface.config.clone(),
            interface.raw.clone(),
            interface.tools.clone(),
        );
        let edits: Vec<_> = (0..1 + rng.below(3))
            .map(|_| random_edit(&mut rng))
            .collect();
        let Some(id) = interface.apply(Actor::Settings, 2, &edits) else {
            assert_eq!(interface.raw, raw, "no entry, no write (case {case})");
            continue;
        };
        changed += 1;
        assert_eq!(interface.undo(), Some(id));
        assert_eq!(interface.raw, raw, "bytes differ after undo (case {case})");
        assert_eq!(interface.config, config, "config differs (case {case})");
        assert_eq!(interface.tools, tools);
    }
    assert!(
        changed > 1000,
        "the generator made too few changes: {changed}"
    );
}

#[test]
fn undoing_the_first_change_removes_the_file_it_made() {
    let mut interface = Interface::default();
    interface.apply(
        Actor::Settings,
        1,
        &[(hide_target("status.words"), Setting::Hidden(true))],
    );
    assert!(interface.raw.is_some());
    interface.undo();
    assert_eq!(interface.raw, None);
    assert!(interface.config.is_default());
}

#[test]
fn an_older_change_reverts_alone_and_leaves_the_later_ones() {
    let mut interface = Interface::default();
    let first = interface
        .apply(
            Actor::Settings,
            1,
            &[(hide_target("status.words"), Setting::Hidden(true))],
        )
        .unwrap();
    interface.apply(
        Actor::Agent("Claude".into()),
        2,
        &[(hide_target("titlebar.search"), Setting::Hidden(true))],
    );
    assert!(interface.revert(first));
    assert!(!interface.hidden("status.words"));
    assert!(interface.hidden("titlebar.search"));
    assert!(!interface.revert(first), "a change is taken back once");
}

#[test]
fn for_every_config_the_ways_back_stay_shown() {
    // Every anchor named hidden at once, and every anchor hidden alone,
    // each in the config file and, for the legacy ones, in the tools.
    let mut every = Interface::default();
    every.config.hidden = ANCHORS.iter().map(|a| a.id.to_string()).collect();
    every.tools = TitlebarTool::ALL.to_vec();
    every
        .config
        .hidden
        .insert("a.place.from.a.newer.version".into());
    for anchor in ANCHORS {
        let mut alone = Interface::default();
        alone.config.hidden.insert(anchor.id.to_string());
        for interface in [&alone, &every] {
            for way in ANCHORS.iter().filter(|a| a.kind == Kind::WayBack) {
                assert!(
                    !interface.hidden(way.id),
                    "{} hidden by {}",
                    way.id,
                    anchor.id
                );
            }
            for region in ANCHORS.iter().filter(|a| a.kind == Kind::Region) {
                assert!(!interface.hidden(region.id));
            }
        }
        assert_eq!(alone.hidden(anchor.id), anchor.may_hide);
    }
    assert!(!every.hidden("a.place.from.a.newer.version"));
    assert_eq!(
        ANCHORS
            .iter()
            .filter(|a| a.kind == Kind::WayBack)
            .map(|a| a.id)
            .collect::<Vec<_>>(),
        ["way.settings", "way.palette", "way.reset_interface"]
    );
}

#[test]
fn a_way_back_cannot_be_hidden_through_a_change_either() {
    let mut interface = Interface::default();
    let edits: Vec<_> = [
        "way.settings",
        "way.palette",
        "way.reset_interface",
        "region.editor",
    ]
    .iter()
    .map(|id| (hide_target(id), Setting::Hidden(true)))
    .collect();
    assert_eq!(interface.apply(Actor::Agent("x".into()), 1, &edits), None);
    assert!(interface.config.is_default());
}

#[test]
fn a_writers_earlier_title_bar_choices_carry_over_unchanged() {
    let mut interface = Interface::default();
    interface.tools = vec![TitlebarTool::Git, TitlebarTool::Browser];
    assert!(interface.hidden("titlebar.git"));
    assert!(!interface.hidden("titlebar.history"));
    interface.apply(
        Actor::Settings,
        1,
        &[(hide_target("titlebar.history"), Setting::Hidden(true))],
    );
    // The other earlier choice, one the map has no place for, is kept.
    assert_eq!(
        interface.tools,
        [
            TitlebarTool::Git,
            TitlebarTool::History,
            TitlebarTool::Browser
        ]
    );
    assert!(interface.config.hidden.is_empty(), "stays in settings.json");
    interface.undo();
    assert_eq!(interface.tools, [TitlebarTool::Git, TitlebarTool::Browser]);
}

#[test]
fn reset_all_is_one_change_that_can_be_taken_back() {
    let mut interface = Interface::default();
    interface.tools = vec![TitlebarTool::Git];
    interface.apply(
        Actor::Settings,
        1,
        &[
            (hide_target("status.words"), Setting::Hidden(true)),
            (
                color_target("agent"),
                Setting::Color(RegionColor {
                    light: Some(0x112233),
                    dark: None,
                }),
            ),
        ],
    );
    let id = interface.reset_all(Actor::Menu, 2).unwrap();
    assert!(interface.config.is_default() && interface.tools.is_empty());
    assert!(interface.revert(id));
    assert!(interface.hidden("status.words") && interface.hidden("titlebar.git"));
    assert_eq!(interface.color("agent").light, Some(0x112233));
}

#[test]
fn an_edit_to_the_file_is_recorded_as_the_files_and_a_bad_one_is_ignored() {
    let mut interface = Interface::default();
    let id = interface
        .adopt_file(Some(r#"{"schema":1,"hidden":["status.words"]}"#), 5)
        .unwrap();
    assert!(interface.hidden("status.words"));
    assert_eq!(interface.history.last().unwrap().by, Actor::File);
    assert_eq!(interface.adopt_file(Some("{ nope"), 6), None);
    assert!(
        interface.hidden("status.words"),
        "kept while the file is bad"
    );
    assert!(interface.revert(id));
    assert!(!interface.hidden("status.words"));
}

#[test]
fn the_history_survives_a_restart() {
    let dir = std::env::temp_dir().join(format!("lattice-interface-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut interface = Interface::default();
    interface.apply(
        Actor::Agent("Claude".into()),
        7,
        &[(hide_target("titlebar.search"), Setting::Hidden(true))],
    );
    interface.save_config(&dir).unwrap();
    interface.save_history(&dir).unwrap();
    let (mut again, problem) = Interface::load(&dir);
    assert_eq!(problem, None);
    assert_eq!(again.history, interface.history);
    assert!(again.hidden("titlebar.search"));
    assert!(again.undo().is_some(), "an undo after a restart works");
    assert_eq!(again.raw, None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A plugin's title bar button is an anchor the writer may hide, named by
/// its plugin and button; a way back is never one (docs/plugins.md, Panels).
#[test]
fn a_plugin_button_id_names_its_plugin_and_button_and_may_be_hidden() {
    let id = plugin_button_id("app.lattice.build-status", "status");
    assert_eq!(id, "titlebar.plugin:app.lattice.build-status:status");
    assert_eq!(
        plugin_button_of(&id),
        Some(("app.lattice.build-status", "status"))
    );
    assert!(may_hide(&id));
    for malformed in [
        "titlebar.plugin:",
        "titlebar.plugin:p",
        "titlebar.plugin::b",
        "titlebar.plugin:p:",
        "titlebar.plugin:p:b:c",
        "titlebar.search",
    ] {
        assert_eq!(plugin_button_of(malformed), None, "{malformed}");
    }
    assert!(!may_hide("titlebar.plugin:p"));
    assert!(!may_hide("way.settings"));
}

// The captain's words: the workspace switcher and the track changes button
// start hidden, and what a writer showed or hid themselves is theirs.
#[test]
fn default_hidden_places_start_hidden_and_a_show_is_kept_across_a_restart() {
    let mut interface = Interface::default();
    assert!(interface.hidden("titlebar.workspaces"));
    assert!(interface.hidden("titlebar.review"));
    assert!(!interface.hidden("titlebar.search"));

    interface.apply(
        Actor::Settings,
        1,
        &[(hide_target("titlebar.workspaces"), Setting::Hidden(false))],
    );
    assert!(!interface.hidden("titlebar.workspaces"));
    assert!(interface.hidden("titlebar.review"));
    let text = interface.raw.clone().unwrap();
    assert!(text.contains("\"shown\""));
    assert!(!text.contains("titlebar.review"));

    let mut restarted = Interface::default();
    restarted.config = InterfaceConfig::parse(&text).unwrap();
    assert!(!restarted.hidden("titlebar.workspaces"));

    interface.apply(
        Actor::Settings,
        2,
        &[(hide_target("titlebar.workspaces"), Setting::Hidden(true))],
    );
    assert!(interface.hidden("titlebar.workspaces"));
    interface.undo();
    assert!(!interface.hidden("titlebar.workspaces"));
}

#[test]
fn a_show_recorded_only_in_the_history_moves_into_the_config_and_reset_spares_other_places() {
    let dir = std::env::temp_dir().join(format!("lattice-fold-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut earlier = Interface::default();
    earlier.apply(
        Actor::Settings,
        1,
        &[
            (hide_target("titlebar.review"), Setting::Hidden(false)),
            (hide_target("status.words"), Setting::Hidden(true)),
        ],
    );
    earlier.apply(
        Actor::Settings,
        2,
        &[(hide_target("status.words"), Setting::Hidden(false))],
    );
    // A config written before `shown` existed names nothing.
    std::fs::write(
        dir.join(CONFIG_FILE),
        r#"{"schema":1,"hidden":[],"colors":{}}"#,
    )
    .unwrap();
    std::fs::write(dir.join(HISTORY_FILE), earlier.history_text()).unwrap();
    let (mut loaded, problem) = Interface::load(&dir);
    assert!(problem.is_none());
    assert!(!loaded.hidden("titlebar.review"));
    assert!(loaded.hidden("titlebar.workspaces"));
    // The file says it now, so a restart needs no history.
    let saved = std::fs::read_to_string(dir.join(CONFIG_FILE)).unwrap();
    assert!(
        InterfaceConfig::parse(&saved)
            .unwrap()
            .shown
            .contains("titlebar.review")
    );
    // A show taken out of the file while the app is closed stays out.
    std::fs::write(
        dir.join(CONFIG_FILE),
        saved.replace("\"titlebar.review\"", ""),
    )
    .ok();
    let text = std::fs::read_to_string(dir.join(CONFIG_FILE)).unwrap();
    assert!(InterfaceConfig::parse(&text).unwrap().shown.is_empty());
    let (removed, _) = Interface::load(&dir);
    assert!(removed.hidden("titlebar.review"));
    // Reset puts back only what is hidden by default or hidden by the writer.
    loaded.reset_all(Actor::Menu, 3);
    assert!(loaded.hidden("titlebar.review") && !loaded.hidden("status.words"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn reset_all_puts_a_default_hidden_place_back_to_hidden() {
    let mut interface = Interface::default();
    interface.apply(
        Actor::Settings,
        1,
        &[(hide_target("titlebar.workspaces"), Setting::Hidden(false))],
    );
    interface.reset_all(Actor::Menu, 2);
    assert!(interface.hidden("titlebar.workspaces"));
}
