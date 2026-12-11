//! The terminal's built-in colour schemes (Settings › Terminal › Colour
//! scheme), each in a light and a dark form.
//!
//! The sixteen ANSI colours, the ground and the ink are the schemes' own
//! published terminal palettes: VS Code's `terminal.ansi*` defaults for Dark+
//! and Light+, GitHub's Primer terminal colours, Atom's One, Ethan
//! Schoonover's Solarized, Catppuccin's Mocha and Latte, Tokyo Night and its
//! light "Day", Dracula (and its light form, Alucard), the Nord palette and
//! Monokai. A scheme that publishes one form only (Nord's snow storm
//! ground, Monokai's light) takes its other form from the same hues on the
//! light ground the theme's editor uses; the terminal still lifts any colour
//! that falls short of 4.5:1 when higher contrast is on.

use gpui::Hsla;

use super::terminal::TerminalColors;
use crate::{Appearance, token_types::hex};

/// A built-in scheme.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scheme {
    Vscode,
    Github,
    One,
    Solarized,
    Catppuccin,
    TokyoNight,
    Dracula,
    Nord,
    Monokai,
}

struct Table {
    ground: u32,
    ink: u32,
    ansi: [u32; 16],
}

impl Scheme {
    pub const ALL: [Scheme; 9] = [
        Scheme::Vscode,
        Scheme::Github,
        Scheme::One,
        Scheme::Solarized,
        Scheme::Catppuccin,
        Scheme::TokyoNight,
        Scheme::Dracula,
        Scheme::Nord,
        Scheme::Monokai,
    ];

    fn table(self, kind: Appearance) -> Table {
        let dark = kind == Appearance::Dark;
        match (self, dark) {
            (Scheme::Vscode, true) => Table {
                ground: 0x1e1e1e,
                ink: 0xcccccc,
                ansi: [
                    0x000000, 0xcd3131, 0x0dbc79, 0xe5e510, 0x2472c8, 0xbc3fbc, 0x11a8cd, 0xe5e5e5,
                    0x666666, 0xf14c4c, 0x23d18b, 0xf5f543, 0x3b8eea, 0xd670d6, 0x29b8db, 0xe5e5e5,
                ],
            },
            (Scheme::Vscode, false) => Table {
                ground: 0xffffff,
                ink: 0x333333,
                ansi: [
                    0x000000, 0xcd3131, 0x00bc00, 0x949800, 0x0451a5, 0xbc05bc, 0x0598bc, 0x555555,
                    0x666666, 0xcd3131, 0x14ce14, 0xb5ba00, 0x0451a5, 0xbc05bc, 0x0598bc, 0xa5a5a5,
                ],
            },
            (Scheme::Github, true) => Table {
                ground: 0x0d1117,
                ink: 0xc9d1d9,
                ansi: [
                    0x484f58, 0xff7b72, 0x3fb950, 0xd29922, 0x58a6ff, 0xbc8cff, 0x39c5cf, 0xb1bac4,
                    0x6e7681, 0xffa198, 0x56d364, 0xe3b341, 0x79c0ff, 0xd2a8ff, 0x56d4dd, 0xf0f6fc,
                ],
            },
            (Scheme::Github, false) => Table {
                ground: 0xffffff,
                ink: 0x24292f,
                ansi: [
                    0x24292f, 0xcf222e, 0x116329, 0x4d2d00, 0x0969da, 0x8250df, 0x1b7c83, 0x6e7781,
                    0x57606a, 0xa40e26, 0x1a7f37, 0x633c01, 0x218bff, 0xa475f9, 0x3192aa, 0x8c959f,
                ],
            },
            (Scheme::One, true) => Table {
                ground: 0x282c34,
                ink: 0xabb2bf,
                ansi: [
                    0x3f4451, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xabb2bf,
                    0x5c6370, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xffffff,
                ],
            },
            (Scheme::One, false) => Table {
                ground: 0xfafafa,
                ink: 0x383a42,
                ansi: [
                    0x383a42, 0xe45649, 0x50a14f, 0xc18401, 0x4078f2, 0xa626a4, 0x0184bc, 0xa0a1a7,
                    0x4f525e, 0xe45649, 0x50a14f, 0xc18401, 0x4078f2, 0xa626a4, 0x0184bc, 0xffffff,
                ],
            },
            (Scheme::Solarized, true) => Table {
                ground: 0x002b36,
                ink: 0x839496,
                ansi: SOLARIZED,
            },
            (Scheme::Solarized, false) => Table {
                ground: 0xfdf6e3,
                ink: 0x657b83,
                ansi: SOLARIZED,
            },
            (Scheme::Catppuccin, true) => Table {
                ground: 0x1e1e2e,
                ink: 0xcdd6f4,
                ansi: [
                    0x45475a, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xbac2de,
                    0x585b70, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xa6adc8,
                ],
            },
            (Scheme::Catppuccin, false) => Table {
                ground: 0xeff1f5,
                ink: 0x4c4f69,
                ansi: [
                    0x5c5f77, 0xd20f39, 0x40a02b, 0xdf8e1d, 0x1e66f5, 0xea76cb, 0x179299, 0xacb0be,
                    0x6c6f85, 0xd20f39, 0x40a02b, 0xdf8e1d, 0x1e66f5, 0xea76cb, 0x179299, 0xbcc0cc,
                ],
            },
            (Scheme::TokyoNight, true) => Table {
                ground: 0x1a1b26,
                ink: 0xc0caf5,
                ansi: [
                    0x15161e, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xa9b1d6,
                    0x414868, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xc0caf5,
                ],
            },
            (Scheme::TokyoNight, false) => Table {
                ground: 0xd5d6db,
                ink: 0x343b58,
                ansi: [
                    0x0f0f14, 0x8c4351, 0x485e30, 0x8f5e15, 0x34548a, 0x5a4a78, 0x0f4b6e, 0x343b58,
                    0x9699a3, 0x8c4351, 0x485e30, 0x8f5e15, 0x34548a, 0x5a4a78, 0x0f4b6e, 0x343b58,
                ],
            },
            (Scheme::Dracula, true) => Table {
                ground: 0x282a36,
                ink: 0xf8f8f2,
                ansi: [
                    0x21222c, 0xff5555, 0x50fa7b, 0xf1fa8c, 0xbd93f9, 0xff79c6, 0x8be9fd, 0xf8f8f2,
                    0x6272a4, 0xff6e6e, 0x69ff94, 0xffffa5, 0xd6acff, 0xff92df, 0xa4ffff, 0xffffff,
                ],
            },
            (Scheme::Dracula, false) => Table {
                ground: 0xf8f8f2,
                ink: 0x1f1f1f,
                ansi: [
                    0x1f1f1f, 0xcb3a2a, 0x14710a, 0x846e15, 0x644ac9, 0xa3144d, 0x036a96, 0xbfbfbf,
                    0x6c664b, 0xd74c3b, 0x198a0d, 0x9b8100, 0x7f64e0, 0xbf1d5f, 0x0583b6, 0xf8f8f2,
                ],
            },
            (Scheme::Nord, true) => Table {
                ground: 0x2e3440,
                ink: 0xd8dee9,
                ansi: NORD,
            },
            (Scheme::Nord, false) => Table {
                ground: 0xeceff4,
                ink: 0x2e3440,
                ansi: NORD,
            },
            (Scheme::Monokai, true) => Table {
                ground: 0x272822,
                ink: 0xf8f8f2,
                ansi: [
                    0x272822, 0xf92672, 0xa6e22e, 0xf4bf75, 0x66d9ef, 0xae81ff, 0xa1efe4, 0xf8f8f2,
                    0x75715e, 0xf92672, 0xa6e22e, 0xf4bf75, 0x66d9ef, 0xae81ff, 0xa1efe4, 0xf9f8f5,
                ],
            },
            (Scheme::Monokai, false) => Table {
                ground: 0xfafafa,
                ink: 0x272822,
                ansi: [
                    0x272822, 0xf92672, 0x7ea90b, 0xb5871b, 0x1f9bb5, 0x7a4fd6, 0x2c9b8f, 0xa59f85,
                    0x75715e, 0xf92672, 0x7ea90b, 0xb5871b, 0x1f9bb5, 0x7a4fd6, 0x2c9b8f, 0xf9f8f5,
                ],
            },
        }
    }

    /// The scheme's colours in its light or dark form.
    pub fn colors(self, kind: Appearance) -> TerminalColors {
        let table = self.table(kind);
        let ground = hex(table.ground);
        let ink = hex(table.ink);
        let mut ansi = [Hsla::default(); 16];
        for (slot, rgb) in ansi.iter_mut().zip(table.ansi) {
            *slot = hex(rgb).hsla();
        }
        // The selection is the scheme's blue over the ground, as a share of
        // it the ink still reads through.
        let blue = hex(table.ansi[4]);
        let (focused, idle) = match kind {
            Appearance::Light => (0.28, 0.16),
            Appearance::Dark => (0.34, 0.20),
        };
        TerminalColors {
            kind,
            ground: ground.hsla(),
            ink: ink.hsla(),
            caret: ink.hsla(),
            selection: blue.alpha(focused),
            selection_inactive: blue.alpha(idle),
            ansi,
        }
    }
}

const SOLARIZED: [u32; 16] = [
    0x073642, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xeee8d5, 0x002b36,
    0xcb4b16, 0x586e75, 0x657b83, 0x839496, 0x6c71c4, 0x93a1a1, 0xfdf6e3,
];

const NORD: [u32; 16] = [
    0x3b4252, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x88c0d0, 0xe5e9f0, 0x4c566a,
    0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x8fbcbb, 0xeceff4,
];

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb(color: Hsla) -> u32 {
        let c = gpui::Rgba::from(color);
        let byte = |v: f32| (v * 255.).round() as u32;
        byte(c.r) << 16 | byte(c.g) << 8 | byte(c.b)
    }

    #[test]
    fn dark_plus_is_vs_codes_own_terminal_palette() {
        let colors = Scheme::Vscode.colors(Appearance::Dark);
        assert_eq!(rgb(colors.ground), 0x1e1e1e);
        assert_eq!(rgb(colors.ink), 0xcccccc);
        assert_eq!(rgb(colors.ansi[1]), 0xcd3131);
        assert_eq!(rgb(colors.ansi[10]), 0x23d18b);
    }

    #[test]
    fn every_scheme_has_a_light_form_on_a_lighter_ground_than_its_dark_one() {
        let luma = |color: Hsla| color.l;
        for scheme in Scheme::ALL {
            let light = scheme.colors(Appearance::Light);
            let dark = scheme.colors(Appearance::Dark);
            assert_eq!(light.kind, Appearance::Light);
            assert_eq!(dark.kind, Appearance::Dark);
            assert!(luma(light.ground) > luma(dark.ground), "{scheme:?}");
            assert!(luma(light.ink) < luma(light.ground), "{scheme:?}");
            assert!(luma(dark.ink) > luma(dark.ground), "{scheme:?}");
        }
    }
}
