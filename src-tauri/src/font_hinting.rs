//! Keep the letter spacing even when the desktop gives X11 apps no font
//! settings. The AppImage always runs under X11, and a Wayland desktop without
//! an XSETTINGS daemon (Hyprland, Sway) tells it nothing about fonts, so GTK
//! falls back to medium hinting. WebKitGTK then takes each letter's width from
//! its hinted shape, rounded to a whole CSS pixel, and the gaps in a word come
//! out visibly uneven. Slight hinting keeps the widths the font was drawn with.

use gtk::prelude::GtkSettingsExt;

/// Needs GTK started, and must precede the first web view.
pub(crate) fn init() {
    let Some(settings) = gtk::Settings::default() else { return };
    // Medium spaces letters unevenly whoever chose it; any other style is the
    // desktop's own choice and stays.
    if settings.gtk_xft_hintstyle().as_deref() == Some("hintmedium") {
        settings.set_gtk_xft_hintstyle(Some("hintslight"));
    }
}
