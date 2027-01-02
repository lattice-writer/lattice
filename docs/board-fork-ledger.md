# Board fork ledger

The native whiteboard is copied from [quiet.md](https://github.com/s1dashu/quiet-md).
This ledger says what became of every upstream commit that touched the board since the copy at `a72c0cda`, up to `71b2a505`.

- **Core** (`gpui/crates/lattice-board-core/`) is upstream's code plus `gpui/patches/lattice-board-core.diff`.
  `scripts/board-upstream.json` names the commit it equals, and `gpui/script/check-board-upstream` fails when the two differ (CI runs it).
- **View** (`gpui/crates/lattice-board/`) is Lattice's own copy, so upstream changes reach it one by one.

To move to a newer upstream:

1. Run `gpui/script/check-board-upstream --new` to list the commits after `reviewed`.
2. Set `core` to the new commit and run `gpui/script/check-board-upstream --write`, editing the patch if it no longer applies.
3. Add a row here for each listed commit, then set `reviewed`.

Statuses:

- **Ported**: taken, in the core and in the view where it has a view part.
- **Done our own way**: Lattice solves the same need differently.
- **Not applicable**: about something Lattice does not have.
- **Not now**: not taken yet; where the row says the core part is in, only the view part waits.

| Commit | Date | Status | Why |
|---|---|---|---|
| `e6a6fc09` | 2026-11-17 | Ported | The first port of the board, which this copy started from plus these changes to it. |
| `e3a2d7a9` | 2026-11-17 | Not applicable | A faster second renderer; Lattice's board has only the GPUI painter. |
| `112d369f` | 2026-11-18 | Not now | About shipping the Xiaolai CJK font, which Lattice does not ship. |
| `f1bf1c57` | 2026-11-18 | Not applicable | The web demo. |
| `6e92b303` | 2026-11-19 | Not applicable | A web-only display fix. |
| `7194677c` | 2026-11-20 | Not applicable | Quiet's interface and document font settings. |
| `e7c330ae` | 2026-11-21 | Not now | Trackpad pinch zoom is a view change, left for the view fixes. |
| `7ca235a5` | 2026-11-21 | Not applicable | A follow-up to Quiet's font settings. |
| `4cfd9a69` | 2026-11-21 | Not now | Downloading the Xiaolai font is a later choice. |
| `d6a835d0` | 2026-11-21 | Not now | Downloadable fonts are a later choice. |
| `2217fb72` | 2026-11-24 | Not applicable | Quiet's design system; Lattice's board chrome uses its own. |
| `06ba0baf` | 2026-11-24 | Not applicable | Quiet's Home and folder model. |
| `69da255b` | 2026-11-24 | Not applicable | Quiet's test harness. |
| `8c41c02d` | 2026-11-24 | Not applicable | Paths in Quiet's library. |
| `736723c2` | 2026-11-25 | Not now | The core part is in; the text editor part is a view fix. |
| `c5f12437` | 2026-11-25 | Not now | A dark theme fix in the view. |
| `132a684c` | 2026-11-25 | Done our own way | Lattice reloads a board changed outside through its own document store and `Board::reconcile`. |
| `92d3e5ff` | 2026-11-25 | Not applicable | Quiet's menu widths. |
| `873bf940` | 2026-11-25 | Not applicable | Quiet's folder model. |
| `86f6c1bf` | 2026-11-26 | Not applicable | Quiet's scrollbars. |
| `bfeb120b` | 2026-11-26 | Not applicable | Rich paste on Windows and Linux; the native app is for the Mac. |
| `09ce3edb` | 2026-11-26 | Not applicable | Quiet's design system chrome; Lattice's board chrome uses its own. |
| `61e6ad55` | 2026-11-26 | Not now | Help rows on a narrow board are a view fix. |
| `e515253c` | 2026-11-26 | Not applicable | Quiet's layout choice for its hint line and insets. |
| `8e22b160` | 2026-11-27 | Not now | About the Xiaolai font. |
| `bf0be1c8` | 2026-11-27 | Not applicable | Quiet's Chinese wording for its tables. |
| `caf4d00e` | 2026-12-02 | Not applicable | Quiet's button styling. |
| `ad71d0c8` | 2026-12-02 | Not applicable | Quiet's alert keys. |
| `7626a883` | 2026-12-02 | Not now | Closing a menu from its trigger is a view fix. |
| `95deab4f` | 2026-12-03 | Not applicable | The web client. |
| `989f2821` | 2026-12-03 | Not applicable | The web client. |
| `187b8482` | 2026-12-03 | Not applicable | The web client. |
| `3b1f4a33` | 2026-12-04 | Not applicable | Quiet's header layout. |
| `bb6c99d6` | 2026-12-05 | Not applicable | iOS. |
| `b6fac811` | 2026-12-05 | Not applicable | iOS. |
| `f97974ea` | 2026-12-05 | Not applicable | The web client. |
| `455d38f4` | 2026-12-05 | Not now | Mermaid is a later choice. |
| `1f576e61` | 2026-12-05 | Not applicable | Web-only fixes. |
| `834d0a40` | 2026-12-05 | Not now | Pasting copied picture files is a view fix. |
| `a059fa49` | 2026-12-05 | Not applicable | Android. |
| `b3f300c9` | 2026-12-09 | Not now | The hand and eraser pointers are a view change. |
| `3b7772e1` | 2026-12-11 | Not applicable | Quiet's panel inside other agents' apps. |
| `51e968a0` | 2026-12-11 | Not now | The core part is in; its new tools and dialogs are a later part, and the sticky note stays hidden. |
| `38181baf` | 2026-12-11 | Not now | Color emoji in exported PNGs is a view fix. |
| `59745d62` | 2026-12-11 | Not now | About the Xiaolai font. |
| `c2f8b127` | 2026-12-11 | Not applicable | A bad squash that `fe3ea79e` reverted. |
| `fe3ea79e` | 2026-12-11 | Not applicable | Reverts `c2f8b127`; together they change nothing. |
| `79b7ef9c` | 2026-12-11 | Not now | The core part is in; charts and Mermaid have no entry point yet. |
| `e5e436b3` | 2026-12-11 | Ported | Core and view: huge and broken numbers are not drawn. |
| `f97871bb` | 2026-12-11 | Not applicable | Quiet's phone layout. |
| `7804cf73` | 2026-12-11 | Not now | Loading Mermaid on the web; Mermaid is a later choice. |
| `4d0dccaa` | 2026-12-12 | Not now | Board shortcuts in the view have not been compared with Lattice's. |
| `ffe16835` | 2026-12-13 | Not applicable | Quiet's crash reports. |
| `c7b5d366` | 2026-12-13 | Ported | Core and view: right-to-left text is aligned right. |
| `5e644900` | 2026-12-14 | Not applicable | Quiet's theme switch in the board menu. |
| `8c22199c` | 2026-12-16 | Not applicable | Quiet's GPUI upgrade; Lattice pins its own GPUI. |
| `1cc78ed7` | 2026-12-16 | Not applicable | Quiet's design system. |
| `0d84cd58` | 2026-12-16 | Not applicable | Quiet's design system. |
| `1ba169da` | 2026-12-16 | Not applicable | Quiet's design system. |
| `97e83e72` | 2026-12-16 | Ported | The core's export of part of a board; Lattice has no render command that uses it. |
| `bd3106ff` | 2026-12-16 | Not applicable | Quiet's page locking. |
| `4d7d05b1` | 2026-12-18 | Not applicable | Quiet's settings refactor. |
| `724c5c0a` | 2026-12-18 | Not applicable | Quiet's app shell refactor. |
| `f55d0114` | 2026-12-18 | Not applicable | Quiet's agent panel; Lattice sends board selections its own way. |
| `fb6d1c13` | 2026-12-18 | Ported | Core layering refactor, taken with the core. |
| `4abee1ee` | 2026-12-18 | Ported | Core layering refactor, taken with the core. |
| `4f480c96` | 2026-12-18 | Not applicable | Quiet's module layout. |
| `76b6419c` | 2026-12-18 | Not applicable | Quiet's module layout. |
| `d10c651d` | 2026-12-18 | Not applicable | Quiet's module layout. |
| `e2e041fb` | 2026-12-18 | Not applicable | Quiet's module layout. |
| `1943878c` | 2026-12-18 | Not applicable | Quiet's module layout. |
| `4b232c56` | 2026-12-18 | Not applicable | Quiet's design system. |
| `5d1400e0` | 2026-12-18 | Not applicable | Follows Quiet's renamed dialog key contexts. |
| `6cb2fc30` | 2026-12-19 | Not applicable | Quiet's overlay order. |
| `ecf7ec09` | 2026-12-20 | Not applicable | Text layout on Windows. |
| `e3ec4354` | 2026-12-21 | Not now | Mostly Quiet's sidebar and phone touch drawing; its view changes are not taken. |
| `9f82e17e` | 2026-12-21 | Ported | Core part; the view part is Windows and Linux keys. |
| `e1cab92e` | 2026-12-24 | Not now | Editing fixes in the view. |
| `4614ac03` | 2026-12-28 | Not applicable | Quiet's file associations. |
| `dba3a98d` | 2026-12-30 | Ported | Core and view: a pasted picture keeps itself when its id is used. |
| `40eb1bfe` | 2026-12-30 | Not applicable | Quiet's clearing of unused files. |
| `b50f3ffa` | 2026-12-30 | Not now | The core part is in; the changed file layer is not copied, and the view part is a view fix. |
| `11eb1eaa` | 2027-01-02 | Ported | Core part of the export fix. |
