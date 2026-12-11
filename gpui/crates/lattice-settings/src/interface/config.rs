//! The interface config file (`interface.json`, schema 1): which anchors
//! are hidden, and the regions' colors, a light and a dark value each.
//! Written the same way every time (sorted ids, one layout), so a config
//! read and written back is the same bytes, and a change followed by its
//! undo leaves the file as it was.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::{Map, Value};

pub const SCHEMA: u64 = 1;

/// A region's colors, as the writer or an agent chose them: `0xRRGGBB`.
/// A missing side leaves the region as the theme paints it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RegionColor {
    pub light: Option<u32>,
    pub dark: Option<u32>,
}

impl RegionColor {
    pub fn is_empty(&self) -> bool {
        self.light.is_none() && self.dark.is_none()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InterfaceConfig {
    /// Anchor ids, including ones this version does not know.
    pub hidden: BTreeSet<String>,
    /// Anchors that are hidden by default which the writer has shown. The
    /// file otherwise records only hiding, so this is what tells a shown one
    /// from one never touched.
    pub shown: BTreeSet<String>,
    /// Region name to color; never an empty color.
    pub colors: BTreeMap<String, RegionColor>,
    /// Keys a newer version wrote, kept so a save does not drop them.
    extra: BTreeMap<String, Value>,
}

#[derive(Serialize)]
struct File<'a> {
    schema: u64,
    hidden: &'a BTreeSet<String>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    shown: &'a BTreeSet<String>,
    colors: BTreeMap<&'a str, StoredColor>,
    #[serde(flatten)]
    extra: &'a BTreeMap<String, Value>,
}

#[derive(Serialize)]
struct StoredColor {
    #[serde(skip_serializing_if = "Option::is_none")]
    light: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dark: Option<String>,
}

pub fn hex(rgb: u32) -> String {
    format!("#{:06x}", rgb & 0xFF_FFFF)
}

/// `#rgb`, `#rrggbb` (any case, the `#` optional).
pub fn parse_hex(text: &str) -> Option<u32> {
    let digits = text.trim().trim_start_matches('#');
    if !digits.is_ascii() {
        return None;
    }
    match digits.len() {
        6 => u32::from_str_radix(digits, 16).ok(),
        3 => {
            let short = u32::from_str_radix(digits, 16).ok()?;
            let (r, g, b) = ((short >> 8) & 0xF, (short >> 4) & 0xF, short & 0xF);
            Some((r * 17) << 16 | (g * 17) << 8 | (b * 17))
        }
        _ => None,
    }
}

impl InterfaceConfig {
    /// Whether nothing is hidden, shown against its default or recolored.
    pub fn is_default(&self) -> bool {
        self.hidden.is_empty() && self.shown.is_empty() && self.colors.is_empty()
    }

    /// The file's text: always this layout, ending in a newline.
    pub fn to_text(&self) -> String {
        let file = File {
            schema: SCHEMA,
            hidden: &self.hidden,
            shown: &self.shown,
            colors: self
                .colors
                .iter()
                .filter(|(_, color)| !color.is_empty())
                .map(|(region, color)| {
                    (
                        region.as_str(),
                        StoredColor {
                            light: color.light.map(hex),
                            dark: color.dark.map(hex),
                        },
                    )
                })
                .collect(),
            extra: &self.extra,
        };
        let mut text = serde_json::to_string_pretty(&file).expect("a config serializes");
        text.push('\n');
        text
    }

    /// The config in `text`. A reading that is not a config says why; a
    /// config from a newer schema is refused rather than half-read. Single
    /// bad entries (a color that is not a hex code) are dropped.
    pub fn parse(text: &str) -> Result<Self, String> {
        let value: Value =
            serde_json::from_str(text).map_err(|error| format!("does not parse: {error}"))?;
        let Value::Object(mut object) = value else {
            return Err("is not a JSON object".into());
        };
        match object.remove("schema") {
            None => {}
            Some(schema) => match schema.as_u64() {
                Some(schema) if schema <= SCHEMA => {}
                Some(_) => return Err("is from a newer version of Lattice".into()),
                None => return Err("has a schema that is not a number".into()),
            },
        }
        let hidden = match object.remove("hidden") {
            Some(Value::Array(ids)) => ids
                .iter()
                .filter_map(|id| id.as_str().map(str::to_string))
                .collect(),
            _ => BTreeSet::new(),
        };
        let shown = match object.remove("shown") {
            Some(Value::Array(ids)) => ids
                .iter()
                .filter_map(|id| id.as_str().map(str::to_string))
                .collect(),
            _ => BTreeSet::new(),
        };
        let mut colors = BTreeMap::new();
        if let Some(Value::Object(stored)) = object.remove("colors") {
            for (region, value) in stored {
                let side = |name: &str| value.get(name).and_then(Value::as_str).and_then(parse_hex);
                let color = RegionColor {
                    light: side("light"),
                    dark: side("dark"),
                };
                if !color.is_empty() {
                    colors.insert(region, color);
                }
            }
        }
        let extra = Map::from_iter(object).into_iter().collect();
        Ok(Self {
            hidden,
            shown,
            colors,
            extra,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_config_reads_back_as_the_same_bytes() {
        let mut config = InterfaceConfig::default();
        config.hidden.insert("titlebar.git".into());
        config.hidden.insert("status.words".into());
        config.colors.insert(
            "project_tree".into(),
            RegionColor {
                light: Some(0xF4EFE6),
                dark: None,
            },
        );
        let text = config.to_text();
        assert_eq!(InterfaceConfig::parse(&text).unwrap().to_text(), text);
        assert!(text.contains("\"light\": \"#f4efe6\""));
    }

    #[test]
    fn keys_from_a_newer_version_survive_a_save_and_a_newer_schema_is_refused() {
        let kept = r##"{"schema":1,"future":{"a":1},"hidden":[],"colors":{}}"##;
        let config = InterfaceConfig::parse(kept).unwrap();
        assert!(config.to_text().contains("\"future\""));
        let error = InterfaceConfig::parse(r#"{"schema":2}"#).unwrap_err();
        assert!(error.contains("newer"));
    }

    #[test]
    fn a_color_that_is_not_hex_is_dropped_and_shorthand_widens() {
        let config = InterfaceConfig::parse(
            r##"{"colors":{"agent":{"light":"red","dark":"#abc"},"editor":{"light":7}}}"##,
        )
        .unwrap();
        assert_eq!(
            config.colors.get("agent"),
            Some(&RegionColor {
                light: None,
                dark: Some(0xAABBCC)
            })
        );
        assert!(!config.colors.contains_key("editor"));
    }
}
