//! Whether the Agent may write the project for Fix all and Ask the agent,
//! and why not. It never writes where the editor is locked, nor for an
//! account Overleaf named read-only or review-only.
//!
//! The write is to the files here, as typing is. What reaches Overleaf is
//! still decided by the sync's own check of the recorded role and by
//! Overleaf itself, so a record gone stale grants nothing there.

use lattice_core::overleaf_rt::Permission;

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentBlock {
    ReadOnly,
    ReviewOnly,
    /// A live project whose channel has not named a role: its editor is
    /// locked too (`may_edit`).
    Unconfirmed,
}

impl AgentBlock {
    /// What the card says: why, and what brings the buttons back.
    pub fn reason(self) -> &'static str {
        match self {
            Self::ReadOnly => t!(
                "This account can only read the Overleaf project, so the Agent can’t edit it. Ask the owner for edit access, then open the project from Overleaf again."
            ),
            Self::ReviewOnly => t!(
                "This account can only suggest changes in the Overleaf project, so the Agent can’t edit it. Ask the owner for edit access, then open the project from Overleaf again."
            ),
            Self::Unconfirmed => t!(
                "Overleaf hasn’t confirmed that you can edit yet. This turns on once the project connects; to repair now, pause sync in Settings › Overleaf."
            ),
        }
    }
}

/// `joined` is the role this window's channel named, `recorded` the one kept
/// with the link, and `live` whether the project collaborates now (linked for
/// the web sync, signed in and not paused).
fn agent_block(
    linked: bool,
    live: bool,
    joined: Option<Permission>,
    recorded: Permission,
) -> Option<AgentBlock> {
    if !linked {
        return None;
    }
    let joined = joined.filter(|role| *role != Permission::Unknown);
    if joined.is_none() && live {
        return Some(AgentBlock::Unconfirmed);
    }
    match joined.unwrap_or(recorded) {
        Permission::ReadOnly => Some(AgentBlock::ReadOnly),
        Permission::Review => Some(AgentBlock::ReviewOnly),
        // Unknown gets here only where the editor is open to typing: git,
        // paused or signed out, on a link from before roles were kept.
        Permission::Owner | Permission::ReadAndWrite | Permission::Unknown => None,
    }
}

impl OverleafBridge {
    pub fn agent_block(&self) -> Option<AgentBlock> {
        let recorded = self.any_link().and_then(|link| link.permission.as_deref());
        agent_block(
            self.linked(),
            self.collaborates(),
            self.joined_permission(),
            Permission::parse(recorded),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Permission::{Owner, ReadAndWrite, ReadOnly, Review, Unknown};

    /// Every combination, against what the user asked for: a project they can
    /// edit offers the repair, and a read-only or review-only account never
    /// gets it.
    #[test]
    fn a_repair_is_offered_exactly_where_the_account_may_edit() {
        let roles = [Owner, ReadAndWrite, Review, ReadOnly, Unknown];
        let joined_roles = [None].into_iter().chain(roles.map(Some));
        for joined in joined_roles {
            for recorded in roles {
                for (linked, live) in [(false, false), (true, false), (true, true)] {
                    let named = joined.filter(|role| *role != Unknown);
                    let offered = !linked
                        || match named {
                            Some(role) => matches!(role, Owner | ReadAndWrite),
                            None => !live && !matches!(recorded, Review | ReadOnly),
                        };
                    assert_eq!(
                        agent_block(linked, live, joined, recorded).is_none(),
                        offered,
                        "linked {linked}, live {live}, joined {joined:?}, recorded {recorded:?}"
                    );
                }
            }
        }
    }
}
