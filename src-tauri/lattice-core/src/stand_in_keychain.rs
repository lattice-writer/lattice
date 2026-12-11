//! A keychain that lives in the process's memory, for scripted e2e runs.
//!
//! Every secret Lattice keeps (literature keys, the Overleaf git token, the
//! model endpoint's key, plugin secrets) goes through `keyring`. On a Mac that
//! reads whatever keychain the process's HOME names: the account's login
//! keychain, or under `script/e2e`'s scratch HOME none, where each read fails
//! after resolving the missing default keychain. `install` swaps `keyring`'s
//! default store for this one before the first entry is made, so the app's own
//! entries save and read back in memory with no Security call, end with
//! nothing saved, and stay off the login keychain in a scenario run on the
//! account's own HOME (`agent-live`).
//! Not covered: the binary's helper modes the Agent runtime starts
//! (`agent-endpoint-key`, `literature`) and the runtime's own `security`
//! sign-in probes. The runtime inherits the run's HOME, so they use the
//! keychain that HOME names; a run reaches them only when a runtime is staged
//! in the checkout or named by `LATTICE_GPUI_RESOURCES`. The probes were not
//! observed under a scratch HOME.

use keyring::credential::{
    Credential, CredentialApi, CredentialBuilder, CredentialBuilderApi, CredentialPersistence,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

type Store = Arc<Mutex<HashMap<(String, String), Vec<u8>>>>;

/// Make every `keyring::Entry` made from now on use memory.
pub fn install() {
    keyring::set_default_credential_builder(Box::new(Builder::default()) as Box<CredentialBuilder>);
}

#[derive(Default)]
struct Builder {
    store: Store,
}

struct Item {
    store: Store,
    key: (String, String),
}

impl CredentialBuilderApi for Builder {
    fn build(
        &self, _target: Option<&str>, service: &str, user: &str,
    ) -> keyring::Result<Box<Credential>> {
        Ok(Box::new(Item {
            store: self.store.clone(),
            key: (service.to_string(), user.to_string()),
        }))
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn persistence(&self) -> CredentialPersistence {
        CredentialPersistence::ProcessOnly
    }
}

impl CredentialApi for Item {
    fn set_secret(&self, secret: &[u8]) -> keyring::Result<()> {
        self.store.lock().expect("stand-in keychain").insert(self.key.clone(), secret.to_vec());
        Ok(())
    }

    fn get_secret(&self) -> keyring::Result<Vec<u8>> {
        self.store
            .lock()
            .expect("stand-in keychain")
            .get(&self.key)
            .cloned()
            .ok_or(keyring::Error::NoEntry)
    }

    fn delete_credential(&self) -> keyring::Result<()> {
        self.store
            .lock()
            .expect("stand-in keychain")
            .remove(&self.key)
            .map(|_| ())
            .ok_or(keyring::Error::NoEntry)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scripted run (LATT-299 part 6) must read and write no keychain: an
    /// entry made after `install` keeps what was saved through any other entry
    /// of the same service and user, forgets it once deleted, and keeps other
    /// users apart.
    #[test]
    fn installed_entries_share_memory_by_service_and_user_and_never_the_keychain() {
        install();
        let service = "app.lattice.stand-in-test.literature";
        // Before anything is written: on a Mac the login keychain would answer
        // the rest of this test the same way, and take the writes.
        assert!(
            keyring::Entry::new(service, "vault")
                .unwrap()
                .get_credential()
                .downcast_ref::<Item>()
                .is_some(),
            "install left keyring's default store in place"
        );
        keyring::Entry::new(service, "vault").unwrap().set_password("sk-one").unwrap();
        assert_eq!(
            keyring::Entry::new(service, "vault").unwrap().get_password().unwrap(),
            "sk-one"
        );
        assert!(matches!(
            keyring::Entry::new(service, "other").unwrap().get_password(),
            Err(keyring::Error::NoEntry)
        ));
        keyring::Entry::new(service, "vault").unwrap().delete_credential().unwrap();
        assert!(matches!(
            keyring::Entry::new(service, "vault").unwrap().get_password(),
            Err(keyring::Error::NoEntry)
        ));
        assert!(matches!(
            keyring::Entry::new(service, "vault").unwrap().delete_credential(),
            Err(keyring::Error::NoEntry)
        ));
    }
}
