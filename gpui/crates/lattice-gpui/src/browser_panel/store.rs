//! Which website data store the Browser panel's pages keep their sign-ins
//! in (`gpui/docs/browser.md`, "Its website data"), on macOS.
//!
//! Each app has a fixed identifier, so every window's panel and every launch
//! share one store; changing one signs every writer out of every site in the
//! panel. A scripted run takes one derived from its `HOME` instead, so it
//! never reads or writes a writer's store, and a relaunch with the same
//! `HOME` finds what the first launch kept.

use gpui::App;

/// Lattice's store (a version-4 UUID, made once).
const MAIN: [u8; 16] = [
    0x37, 0x05, 0xa4, 0xe4, 0x03, 0xc5, 0x42, 0x31, 0x83, 0x6b, 0x59, 0x3d, 0x41, 0x29, 0x0c, 0x4e,
];
/// Lattice Beta's store.
const BETA: [u8; 16] = [
    0x05, 0xf1, 0x8b, 0xff, 0x02, 0x51, 0x4a, 0xf7, 0x9c, 0x35, 0x85, 0x3e, 0x3d, 0xc7, 0x02, 0x43,
];

/// The store this app's Browser panel uses.
pub fn identifier(cx: &App) -> [u8; 16] {
    if crate::settings::scripted(cx) {
        let home = std::env::var_os("HOME").unwrap_or_default();
        return derived(home.as_encoded_bytes());
    }
    if crate::flavor::current().native_lattice {
        MAIN
    } else {
        BETA
    }
}

/// A UUID that `seed` alone decides: two 64-bit FNV-1a hashes of it, with
/// the version-4 and RFC 4122 variant bits WebKit's identifiers carry.
/// FNV, not the standard library's hasher, whose output may change between
/// Rust releases.
fn derived(seed: &[u8]) -> [u8; 16] {
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut out = [0u8; 16];
    for (half, offset) in [0xcbf2_9ce4_8422_2325_u64, 0x8422_2325_cbf2_9ce4]
        .into_iter()
        .enumerate()
    {
        let hash = seed.iter().fold(offset, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(PRIME)
        });
        out[half * 8..half * 8 + 8].copy_from_slice(&hash.to_be_bytes());
    }
    out[6] = (out[6] & 0x0f) | 0x40;
    out[8] = (out[8] & 0x3f) | 0x80;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The brief's rule: a scripted run never touches the writer's own
    /// website data, and its relaunch finds its own again.
    #[test]
    fn a_scripted_run_keeps_a_store_of_its_own_per_home() {
        let first = derived(b"/private/var/folders/x1/T/lattice-e2e-a");
        let second = derived(b"/private/var/folders/x1/T/lattice-e2e-b");
        assert_eq!(first, derived(b"/private/var/folders/x1/T/lattice-e2e-a"));
        assert_ne!(first, second);
        for derived in [first, second] {
            assert_ne!(derived, MAIN);
            assert_ne!(derived, BETA);
            assert_eq!(derived[6] >> 4, 4, "version 4");
            assert_eq!(derived[8] >> 6, 0b10, "RFC 4122 variant");
        }
    }
}
