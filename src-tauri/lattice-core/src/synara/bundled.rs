//! Whether this build carries the agent's service at all.

use super::SynaraRuntime;

impl SynaraRuntime {
    /// All the Get started checklist needs to list its Agent step: where the
    /// service is carried the agent runs, in the sandbox or under review.
    pub fn is_bundled(&self) -> bool {
        self.external_origin.is_some() || self.server_entry.is_file()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    /// Intent: LATT-282 linux-agent; the checklist lists the Agent step
    /// exactly where the build carries the service.
    #[test]
    fn a_build_is_bundled_when_it_carries_the_service() {
        let root = TempDir::new("synara-bundled");
        let mut runtime = SynaraRuntime::default();
        runtime.server_entry = root.join("server.mjs");
        assert!(!runtime.is_bundled());
        root.write("server.mjs", "");
        assert!(runtime.is_bundled());
    }
}
