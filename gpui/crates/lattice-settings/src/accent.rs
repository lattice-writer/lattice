//! The accent colour: a preset, a custom colour, or the chosen theme's own.

use serde::Serialize;

use crate::{AccentPreset, Choice as _};

/// An accent preset, a custom colour as lowercase `#rrggbb`, or the chosen
/// theme's own accent (`"theme"`, decision L13).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Accent {
    Preset(AccentPreset),
    Custom(String),
    Theme,
}

impl Default for Accent {
    fn default() -> Self {
        Accent::Preset(AccentPreset::default())
    }
}

impl Accent {
    pub fn tag(&self) -> &str {
        match self {
            Accent::Preset(preset) => preset.tag(),
            Accent::Custom(hex) => hex,
            Accent::Theme => "theme",
        }
    }

    /// A stored accent (`normalizeAccent`), or `None` when it is neither a
    /// preset nor a hex colour.
    pub fn parse(value: &str) -> Option<Accent> {
        if let Some(preset) = AccentPreset::from_tag(value) {
            return Some(Accent::Preset(preset));
        }
        if value == "theme" {
            return Some(Accent::Theme);
        }
        let hex = value.strip_prefix('#')?;
        (hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| Accent::Custom(value.to_ascii_lowercase()))
    }

    /// The custom colour's channels, 0–255.
    pub fn custom_rgb(&self) -> Option<[u8; 3]> {
        let Accent::Custom(hex) = self else {
            return None;
        };
        let channel = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
        Some([channel(1)?, channel(3)?, channel(5)?])
    }
}

impl Serialize for Accent {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.tag())
    }
}
