//! Settings › Plugins › Ask before turning on a panel an agent wrote.

use serde::Serialize;

use super::{Choice, choice};

choice!(
    /// When Lattice asks before turning on a panel an agent wrote. `NewAccess`
    /// asks only when the panel needs the network, the bibliography or saved
    /// secrets; the project's context and the app's own data run at once.
    PanelConsent {
        NewAccess = "new-access",
        Always = "always",
        Never = "never",
    } default NewAccess
);
