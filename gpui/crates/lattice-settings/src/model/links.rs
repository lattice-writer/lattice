//! Settings › Agent › Display › Open links in (`gpui/docs/browser.md`).

use serde::Serialize;

use super::Choice;

choice!(
    /// Where a web link the Agent opens goes: the default browser, as
    /// before, or the Browser panel docked in the window (macOS). A link's
    /// own Open link in choice wins over it for that link.
    LinkDestination {
        External = "external",
        Panel = "panel",
    } default External
);
