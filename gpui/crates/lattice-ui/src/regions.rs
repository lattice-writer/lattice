//! The regions of the window the writer can recolor (the interface config's
//! `colors`): each takes a light and a dark value, and the palette fits
//! the one for the appearance in use so the text on it stays readable.

use crate::Appearance;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Region {
    Titlebar,
    ProjectTree,
    Papers,
    Agent,
    Editor,
    PdfGround,
}

impl Region {
    pub const ALL: [Region; 6] = [
        Region::Titlebar,
        Region::ProjectTree,
        Region::Papers,
        Region::Agent,
        Region::Editor,
        Region::PdfGround,
    ];

    /// The name the config file and the interface map know it by.
    pub fn id(self) -> &'static str {
        match self {
            Region::Titlebar => "titlebar",
            Region::ProjectTree => "project_tree",
            Region::Papers => "papers",
            Region::Agent => "agent",
            Region::Editor => "editor",
            Region::PdfGround => "pdf_ground",
        }
    }

    pub fn from_id(id: &str) -> Option<Region> {
        Region::ALL.into_iter().find(|region| region.id() == id)
    }

    fn slot(self) -> usize {
        Region::ALL.iter().position(|r| *r == self).unwrap_or(0)
    }
}

/// One region's two chosen colors, `0xRRGGBB`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pick {
    pub light: Option<u32>,
    pub dark: Option<u32>,
}

impl Pick {
    pub fn for_appearance(self, appearance: Appearance) -> Option<u32> {
        match appearance {
            Appearance::Light => self.light,
            Appearance::Dark => self.dark,
        }
    }
}

/// Every region's picks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RegionPicks([Pick; 6]);

impl RegionPicks {
    pub fn get(&self, region: Region) -> Pick {
        self.0[region.slot()]
    }

    pub fn set(&mut self, region: Region, pick: Pick) {
        self.0[region.slot()] = pick;
    }
}
