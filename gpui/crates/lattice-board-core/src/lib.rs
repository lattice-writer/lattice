// Tests set up their files and text directly.
#![cfg_attr(test, allow(clippy::disallowed_methods))]
// Copied from quiet.md (https://github.com/s1dashu/quiet-md), a Rust port of
// Excalidraw (https://github.com/excalidraw/excalidraw @ 3a317b5), for
// Lattice's native whiteboard. quiet.md: MIT License, Copyright (c) 2026
// s1dashu. Excalidraw: MIT License, Copyright (c) 2020 Excalidraw. See
// THIRD_PARTY_NOTICES.md.

//! The whiteboard's engine, free of any UI: quiet.md's port of Excalidraw's
//! model, geometry, editing algorithms and history (`board`) over its data
//! (`board_model`). The GPUI view is `lattice-board`.
//!
//! `board`, `board_model` and `order_key` are quiet.md's files, matching the
//! commit recorded in `scripts/board-upstream.json`, which
//! `gpui/script/check-board-upstream` checks (docs/board-fork-ledger.md);
//! change them through `gpui/patches/lattice-board-core.diff`.

// The ported functions keep Excalidraw's signatures and shapes, so each
// stays traceable to its upstream counterpart.
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::large_enum_variant
)]

pub mod board;
pub mod board_model;
pub mod order_key;
mod time;
pub mod whiteboard;
