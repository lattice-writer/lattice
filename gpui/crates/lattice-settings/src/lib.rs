//! Lattice's preferences for the GPUI app.
//!
//! [`Settings`] is the Tauri app's set (`src/settings/app-settings.ts`):
//! the theme preference, the appearance settings, the automatic build and
//! the "Your name" signature, typed, with the same defaults and the same
//! reading of a stored value. The GPUI app keeps them as JSON in
//! `settings.json` in its state directory, which it watches, so an edit made
//! there (or by another window) applies as it lands; the first run reads the
//! Tauri app's own choices from its WebKit storage instead ([`import`]).

// Tests set up their files and text directly.
#![cfg_attr(test, allow(clippy::disallowed_methods))]

mod accent;
pub mod catalog;
mod editor_type;
pub mod import;
pub mod interface;
pub mod migrate;
mod model;
mod run_commands;

use std::path::{Path, PathBuf};

pub use accent::*;
pub use editor_type::*;
mod recents_shown;
mod tab_limit;
pub use model::*;
pub use recents_shown::{
    DEFAULT_RECENT_PROJECTS_SHOWN, RECENT_PROJECTS_SHOWN_CHOICES, palette_recent_projects,
};
pub use run_commands::RunCommands;
pub use tab_limit::{DEFAULT_OPEN_TAB_LIMIT, OPEN_TAB_LIMIT_RANGE};

/// The settings file's name in the app's state directory.
pub const FILE_NAME: &str = "settings.json";

/// How the settings were found at startup.
#[derive(Debug)]
pub enum Loaded {
    /// From the GPUI app's own file.
    File(Settings),
    /// Imported from the Tauri app's storage (and written to the file).
    Imported(import::Imported),
    /// Nothing to read: the defaults.
    Defaults(Settings),
}

impl Loaded {
    pub fn settings(&self) -> &Settings {
        match self {
            Loaded::File(settings) | Loaded::Defaults(settings) => settings,
            Loaded::Imported(imported) => &imported.settings,
        }
    }
}

/// The settings in the file at `path`, or why they cannot be read: `None`
/// when there is no file.
fn parse(path: &Path) -> Option<Result<Settings, String>> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(parse_text(path, &text))
}

/// The settings `text`, the file at `path`, holds, or why it does not read.
fn parse_text(path: &Path, text: &str) -> Result<Settings, String> {
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(value)
            if value
                .get("version")
                .and_then(serde_json::Value::as_u64)
                .is_none_or(|version| version <= FILE_VERSION) =>
        {
            Ok(Settings::from_value(&value))
        }
        Ok(_) => Err(format!(
            "{} is from a newer version of Lattice",
            path.display()
        )),
        Err(error) => Err(format!("{} does not parse: {error}", path.display())),
    }
}

/// Move the file at `path` aside to `settings.json.unreadable` (or
/// `.unreadable.2`, `.3`… when that is taken), so no save overwrites it.
#[allow(clippy::disallowed_methods, reason = "app state, not a project file")]
fn set_aside(path: &Path) {
    let aside = (1..)
        .map(|n| match n {
            1 => path.with_extension("json.unreadable"),
            n => path.with_extension(format!("json.unreadable.{n}")),
        })
        .find(|aside| !aside.exists())
        .expect("an unused name");
    match std::fs::rename(path, &aside) {
        Ok(()) => log::warn!("moved {} aside to {}", path.display(), aside.display()),
        Err(error) => log::warn!("could not move {} aside: {error}", path.display()),
    }
}

/// The settings in the file at `path` at startup; `None` when there is
/// none. A file that does not parse, or one from a newer version of the
/// layout, is set aside and reads as the defaults.
pub fn read(path: &Path) -> Option<Settings> {
    match parse(path)? {
        Ok(settings) => Some(settings),
        Err(reason) => {
            log::warn!("{reason}");
            set_aside(path);
            Some(Settings::default())
        }
    }
}

/// The settings in the file at `path` as it changes while the app runs;
/// `None` when there is none or it cannot be read (a typo mid-edit, a
/// half-written save, a newer layout), which leaves the file where it is
/// so the settings in use stay until it reads again.
pub fn read_live(path: &Path) -> Option<Settings> {
    parse(path)?
        .inspect_err(|reason| log::warn!("{reason}; keeping the settings in use"))
        .ok()
}

/// Add to `value` the `userSet` list: the settings the file at `path` held
/// as the writer's choices, plus every one whose value `value` changes.
/// A missing file is the first write and records nothing.
fn note_user_changes(path: &Path, value: &mut serde_json::Value) {
    use serde_json::Value;
    let Some(before) = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
    else {
        return;
    };
    let mut set: std::collections::BTreeSet<String> = before
        .get(USER_SET_KEY)
        .and_then(Value::as_array)
        .map(|keys| {
            keys.iter()
                .filter_map(|k| k.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    // An older file is compared as this version reads it (the new defaults
    // taken), so only what the writer changes from there counts.
    let before = if before
        .get("defaults")
        .and_then(Value::as_u64)
        .is_some_and(|generation| generation >= DEFAULTS_GENERATION)
    {
        before
    } else {
        Settings::from_value(&before).to_value()
    };
    let (Some(old), Some(new)) = (before.as_object(), value.as_object()) else {
        return;
    };
    let bookkeeping = ["version", "defaults", USER_SET_KEY];
    for (key, now) in new
        .iter()
        .filter(|(key, _)| !bookkeeping.contains(&key.as_str()))
    {
        match (key.as_str(), old.get(key), now) {
            ("appearance", Some(Value::Object(was)), Value::Object(is)) => {
                for (name, now) in is {
                    if was.get(name) != Some(now) {
                        set.insert(format!("appearance.{name}"));
                    }
                }
            }
            (_, was, now) if was != Some(now) => {
                set.insert(key.clone());
            }
            _ => {}
        }
    }
    if let Some(object) = value.as_object_mut()
        && !set.is_empty()
    {
        object.insert(USER_SET_KEY.into(), set.into_iter().collect());
    }
}

fn note_chosen(value: &mut serde_json::Value, key: &str) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    let set = object
        .entry(USER_SET_KEY)
        .or_insert_with(|| serde_json::Value::Array(Vec::new()));
    if let Some(set) = set.as_array_mut()
        && !set.iter().any(|chosen| chosen.as_str() == Some(key))
    {
        set.push(key.into());
    }
}

/// An older version's import wrote the Tauri app's "off" for Also save full
/// text without recording it, so the file at `path` reads as on. The Tauri
/// app stores that switch only when the writer clicks it, so an "off" still in
/// its storage is theirs: keep it, and record it. Called before anything reads
/// or rewrites an older file.
pub(crate) fn keep_the_tauri_apps_full_text_off(path: &Path, website_data: Option<&Path>) {
    let unrecorded = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .is_some_and(|value| {
            value.get("saveFullText") == Some(&serde_json::Value::Bool(false))
                && Settings::from_value(&value).save_full_text
        });
    if !unrecorded
        || website_data
            .and_then(import::import_from)
            .is_none_or(|tauri| tauri.settings.save_full_text)
    {
        return;
    }
    let Some(mut settings) = read_live(path) else {
        return;
    };
    settings.save_full_text = false;
    if let Err(error) = write(path, &settings) {
        log::warn!("could not write {}: {error:#}", path.display());
    }
}

/// Write the file whole beside the target, then move it over, so a crash
/// mid-write leaves the old file. A file there that does not read (a hand
/// edit with a typo, a newer layout) is set aside first, not overwritten.
#[allow(clippy::disallowed_methods, reason = "app state, not a project file")]
pub fn write(path: &Path, settings: &Settings) -> anyhow::Result<()> {
    write_with(path, settings, |_| {})
}

/// [`write`], with a last say on the file's value before it is written.
#[allow(clippy::disallowed_methods, reason = "app state, not a project file")]
fn write_with(
    path: &Path,
    settings: &Settings,
    adjust: impl FnOnce(&mut serde_json::Value),
) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if let Some(Err(reason)) = parse(path) {
        log::warn!("{reason}");
        set_aside(path);
    }
    let partial = path.with_extension("json.partial");
    let mut value = settings.to_value();
    note_user_changes(path, &mut value);
    // On is the default, so off is always the writer's choice: recorded even
    // on a first write (an import), so that it survives an older version
    // rewriting the file under its own defaults generation.
    if !settings.save_full_text {
        note_chosen(&mut value, "saveFullText");
    }
    adjust(&mut value);
    let mut text = serde_json::to_string_pretty(&value)?;
    text.push('\n');
    std::fs::write(&partial, text)?;
    std::fs::rename(&partial, path)?;
    Ok(())
}

/// The settings at startup: the file at `path` if there is one; else the
/// Tauri app's, imported from `tauri_storage` (its `WebsiteData` directory)
/// and written to `path`; else the defaults.
pub fn load(path: &Path, tauri_storage: Option<&Path>) -> Loaded {
    keep_the_tauri_apps_full_text_off(path, tauri_storage);
    if let Some(settings) = read(path) {
        return Loaded::File(settings);
    }
    match tauri_storage.and_then(import::import_from) {
        Some(imported) => {
            log::info!(
                "imported the Tauri app's settings from {} ({})",
                imported.source.display(),
                imported.keys.join(", ")
            );
            if let Err(error) = write(path, &imported.settings) {
                log::warn!("could not write {}: {error:#}", path.display());
            }
            Loaded::Imported(imported)
        }
        None => Loaded::Defaults(Settings::default()),
    }
}

/// `dir/settings.json`.
pub fn file_in(dir: &Path) -> PathBuf {
    dir.join(FILE_NAME)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lattice-settings-file-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_first_change_after_the_upgrade_is_recorded_as_the_writers() {
        let dir = scratch("user-set");
        let path = file_in(&dir);
        std::fs::write(
            &path,
            r#"{"version":1,"appearance":{"maxOpenTabs":0,"editorSpellcheck":true}}"#,
        )
        .unwrap();
        // Reading takes the new defaults; writing them back is not a choice.
        let mut settings = read(&path).unwrap();
        assert_eq!(settings.appearance.max_open_tabs, 10);
        settings.appearance.editor_spellcheck = false;
        write(&path, &settings).unwrap();
        let stored: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            stored["userSet"],
            serde_json::json!(["appearance.editorSpellcheck"])
        );
        settings.appearance.max_open_tabs = 0;
        write(&path, &settings).unwrap();
        let stored: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            stored["userSet"],
            serde_json::json!(["appearance.editorSpellcheck", "appearance.maxOpenTabs"])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // The captain's words: "默认改成下载全文"; a choice already made is kept.
    #[test]
    fn a_save_over_an_older_file_keeps_the_full_text_choice() {
        let dir = scratch("full-text");
        let path = file_in(&dir);
        std::fs::write(
            &path,
            r#"{"version":1,"defaults":2,"saveFullText":false,"userSet":["saveFullText"]}"#,
        )
        .unwrap();
        let mut settings = read(&path).unwrap();
        settings.author_name = "Ada".into();
        write(&path, &settings).unwrap();
        assert!(!read(&path).unwrap().save_full_text);
        std::fs::write(
            &path,
            r#"{"version":1,"defaults":2,"saveFullText":false,"userSet":["authorName"]}"#,
        )
        .unwrap();
        let settings = read(&path).unwrap();
        write(&path, &settings).unwrap();
        let stored: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(stored["saveFullText"], serde_json::json!(true));
        assert_eq!(stored["userSet"], serde_json::json!(["authorName"]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_file_without_tauri_storage_is_the_defaults() {
        let dir = scratch("missing");
        let loaded = load(&file_in(&dir), Some(&dir.join("nothing")));
        assert!(matches!(loaded, Loaded::Defaults(_)));
        assert!(!file_in(&dir).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn written_settings_read_back() {
        let dir = scratch("roundtrip");
        let mut settings = Settings::default();
        settings.appearance.tint = Tint::Mist;
        write(&file_in(&dir), &settings).unwrap();
        assert!(matches!(load(&file_in(&dir), None), Loaded::File(read) if read == settings));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unreadable_file_is_set_aside_and_reads_as_the_defaults() {
        let dir = scratch("unreadable");
        let path = file_in(&dir);
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(read(&path), Some(Settings::default()));
        assert!(path.with_extension("json.unreadable").exists());
        std::fs::write(&path, r#"{"version": 99, "themePreference": "dark"}"#).unwrap();
        assert_eq!(read(&path), Some(Settings::default()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_over_an_unreadable_file_keeps_it_aside() {
        let dir = scratch("save-over");
        let path = file_in(&dir);
        let typo = "{ \"themePreference\": \"dark\", }";
        std::fs::write(&path, typo).unwrap();
        std::fs::write(path.with_extension("json.unreadable"), "older").unwrap();
        write(&path, &Settings::default()).unwrap();
        assert_eq!(read_live(&path), Some(Settings::default()));
        assert_eq!(
            std::fs::read_to_string(path.with_extension("json.unreadable")).unwrap(),
            "older"
        );
        assert_eq!(
            std::fs::read_to_string(path.with_extension("json.unreadable.2")).unwrap(),
            typo
        );
        write(&path, &Settings::default()).unwrap();
        assert!(!path.with_extension("json.unreadable.3").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unreadable_file_while_running_is_left_in_place_and_reads_as_nothing() {
        let dir = scratch("live");
        let path = file_in(&dir);
        let typo = "{ \"themePreference\": \"dark\", }";
        std::fs::write(&path, typo).unwrap();
        assert_eq!(read_live(&path), None);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), typo);
        assert!(!path.with_extension("json.unreadable").exists());
        std::fs::write(&path, r#"{"version": 99, "themePreference": "dark"}"#).unwrap();
        assert_eq!(read_live(&path), None);
        assert!(path.exists());
        assert!(!path.with_extension("json.unreadable").exists());
        std::fs::write(&path, r#"{"themePreference": "dark"}"#).unwrap();
        assert_eq!(
            read_live(&path).map(|settings| settings.theme_preference),
            Some(ThemePreference::Dark)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
