# trellis (GPUI port)

Trellis by Dan Fessler (<https://github.com/DanFessler/trellis>), version 0.2.0, ported to Rust and GPUI for Lattice's GPUI app, with the behaviour of Lattice's patch to it (`patches/@danfessler__trellis@0.2.0.patch` in the repository root).

Uses Trellis by DanFessler - github.com/DanFessler/trellis

## License

**This crate is distributed under GPL-3.0-or-later as part of Lattice's GPUI app (`gpui/`), by written permission of Trellis's author Dan Fessler; it is not under Apache-2.0.**
Upstream Trellis 0.2.0 is licensed under the Trellis Public License v1.0, whose original files ([`LICENSE.md`](LICENSE.md), [`LICENSE-NONCOMMERCIAL.md`](LICENSE-NONCOMMERCIAL.md) and [`LICENSE-COMMERCIAL.md`](LICENSE-COMMERCIAL.md)) are retained verbatim in this directory alongside the copyright headers in every ported source file and the attribution above.
On December 18, 2026, in reply to a request for written permission to distribute Lattice's Rust/GPUI port of Trellis 0.2.0 (`gpui/crates/trellis`) under GPL-3.0-or-later as part of Lattice's native Mac app while keeping his copyright notices and attribution, Dan Fessler wrote by email:

> Thanks for reaching out and checking. Yes this should be fine, though please consider contributing to me as a github sponsor if you can. Really awesome work with Lattice and the rust port of Trellis.

Nothing in this crate may be moved into Lattice's Apache-2.0 tree.

## What it holds

- `model/`: the layout document (splits, tab groups, a stage, floating and hidden panels, views) and the pure functions over it, JSON-compatible with Trellis's `LayoutDocument`.
- `runtime/`: the engine, without a UI toolkit: layout with minimum sizes, docking and drag targets, tab sorting, dividers with their rubber band and spring, floating and hidden panels, the camera's framing and free navigation, the keymap, the panel menu, and the motion.
- `view/` (feature `gpui`, on by default): the engine as a GPUI view, drawing each frame through a `Skin` the app implements.

Its tests (`cargo test -p trellis --no-default-features`) drive the engine without a window.
