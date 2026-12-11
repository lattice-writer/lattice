# Lattice documentation

Lattice is a local-first LaTeX and Markdown writing environment. Macs run the
native app in [`gpui/`](../gpui/README.md); Windows and Linux run the classic
Tauri 2 (Rust) shell around a React 19 / TypeScript / Vite 8 frontend. Both share
`src-tauri/lattice-core`, a bundled AI-agent sidecar (Synara) and Overleaf sync.

## Start here

Read in this order if you are new:

1. [`../README.md`](../README.md) — what the product is, how to install and run it.
2. [`../CONTRIBUTING.md`](../CONTRIBUTING.md) — how to set up a dev environment and get a change merged.
3. **[`architecture.md`](architecture.md)** — the two apps, the processes and windows (Rust host, web view workspace window, Node sidecar) and what crosses each boundary; the Rust command surface; the on-disk `.research/` layout; the bundle and startup constraints; the design-system contract.
4. **[`codebase-map.md`](codebase-map.md)** — "if you want to change X, start at Y"; how `src/` is split into domain directories and what stays at its root; one line per Rust module; the files that matter; the known rough edges.
5. Then whichever subsystem doc below matches what you are touching.

`../CLAUDE.md` is the always-loaded steering for AI coding agents: a few
non-obvious gotchas plus pointers into these documents, starting with
[`agent-validation.md`](agent-validation.md). Where it disagrees with
`architecture.md`, the longer document usually has the fuller story — but do not treat a `path:line` citation as a tiebreaker on its
own. Line numbers in `architecture.md` and `codebase-map.md` are spot-checked
pointers, not guarantees, and they drift with every commit; the durable anchors
are file names, function names and constant names. When it matters, grep.

## Index

By reader. Each table says what a document covers and whether it is current.

### Writers and users

Documents for people who use Lattice rather than change it.

| Document | What it covers | Status |
| --- | --- | --- |
| [`guide/`](guide/README.md) | **For writers:** the user guide, in English and Simplified Chinese (`guide/zh-CN/`): getting started, writing, citations, builds, history, Overleaf, boards, the Agent, plugins and themes, workspaces, settings and troubleshooting. Published to the website by `user-guide.yml` and opened by Help ▸ User Guide. | Current. Updated with every release ([`release-process.md`](release-process.md#where-the-changelog-lives)). |
| [`zotero-and-notes.md`](zotero-and-notes.md) | For writers: importing papers from Zotero into Papers, and adding Zotero and Heptabase MCP servers to the Agent panel's CLI. | Current |
| [`windows.md`](windows.md) | The classic app on Windows: requirements, the experimental installer, how it is built and checked, running it from source. | Current |

### Contributors

Start here before a change: how the code is laid out, how to prove a change, how to see the app run.

| Document | What it covers | Status |
| --- | --- | --- |
| [`architecture.md`](architecture.md) | Process boundaries, the Rust backend, the on-disk data model, performance/bundle constraints, the design-system contract, the `pnpm check` gate. | Current |
| [`codebase-map.md`](codebase-map.md) | Where to start for each feature area; directory inventory; domain decomposition of `src/`; the `src-tauri/` modules (core and shell); the files that matter; known rough edges. | Current |
| [`agent-validation.md`](agent-validation.md) | For coding agents: proving a change, reading a failed check, the checkpoint/resume recipe, reading report evidence, and the review trigger. | Current |
| [`driving-the-app.md`](driving-the-app.md) | Seeing the app run: the mock-backend page for UI work and screenshots, the website's demo, the browser-hosted real app, and the real-window measurement lab (`scripts/perf-lab.mjs`), with the `latticetest` isolation rules. | Current |
| [`design-system.md`](design-system.md) | Typography, density, palette and spacing decisions — the reasoning behind the tokens that `src/styles/tokens.test.ts` enforces. | Current |
| [`performance.md`](performance.md) | How to measure (the `pnpm perf:bench` interaction benchmark CI gates on, the `lattice-perf` dev-app probe, the real-window lab), the React Compiler status and open directions. | Current |
| [`ab-benchmark.md`](ab-benchmark.md) | Black-box A/B benchmark of the classic v0.16.19 release against the native Mac build (`scripts/ab-bench.mjs`): what it measures, its light mode for any Mac, its full mode on a GitHub-hosted runner (`.github/workflows/ab-bench.yml`), and the first size numbers. | Current |
| [`logging.md`](logging.md) | Where `lattice.log` lives, the one-line-per-operation wide events and their fields, reading them for a bug report, `LATTICE_LOG` for more detail, adding an event. | Current |
| [`release-process.md`](release-process.md) | How a release is cut: `scripts/bump-version.mjs`, the tag push, what `.github/workflows/release.yml` builds, signs and publishes, and why GitHub Releases is the changelog. macOS Apple silicon, plus the Intel-based Mac build `.github/workflows/macos-intel.yml` and the experimental Linux AppImage `.github/workflows/linux-appimage.yml` attach afterwards. | Current |

### Subsystems

Read the one that matches what you are touching.

| Document | What it covers | Status |
| --- | --- | --- |
| [`plugins.md`](plugins.md) | How plugins run (a separate process per plugin, started on a command) and what Lattice gives them; authors start from `plugin-api/`, `plugin-sdk/` and `examples/`. | Current |
| [`themes.md`](themes.md) | The `lattice-theme.json` format: a theme is data that gives literal colors to the design system's base roles. | Current |
| [`public-literature-service.md`](public-literature-service.md) | The `lattice-literature` Worker in `literature-worker/`: its endpoint and operation. | Current |
| [`overleaf-protocol.md`](overleaf-protocol.md) | The Overleaf bridge: provenance ledger with pinned upstream commits, the license boundary, why the transport is Socket.IO **0.9**, the protocol and data invariants, the opt-in cloud tests, and what a wire-level change has to come with. | Current. Read it before touching `src/overleaf/` or `src-tauri/lattice-core/src/overleaf*.rs`. |
| [`synara-runtime.md`](synara-runtime.md) | The bundled agent sidecar: how to work without building it, the runtime boundary, the tool catalog the model actually sees, staging and pruning, and the upstream-sync procedure for a pin change. | Current. Its tool-count figures are dated measurements — re-run the commands it gives rather than quoting them. |
| [`synara-fork-ledger.md`](synara-fork-ledger.md) | What each Synara pin brought into the fork, the fork's size against upstream, and how the embedded panels behave against the current pin. | Current. Each pin change updates it; its fork-size figures are dated measurements. |
| [`editable-figures.md`](editable-figures.md) | Figures pasted from a drawing program with their source file: the clipboard manifest, what Lattice does on paste. | Current |
| [`../gpui/README.md`](../gpui/README.md) | The native Mac app: one page per feature under [`../gpui/docs/`](../gpui/docs/), what is not yet ported, packaging and CI. | Current |

### Records

Dated or frozen: history, evaluations and provenance. Re-measure before quoting a number.

| Document | What it covers | Status |
| --- | --- | --- |
| [`performance-history.md`](performance-history.md) | Every dated performance investigation, oldest first: what was slow, what changed, and the before/after tables `pnpm perf:evidence` recomputes. | Historical log. Its numbers are dated measurements; re-measure before quoting. |
| [`visual-editor-spec.md`](visual-editor-spec.md) | The clean-room behavioral specification of the visual Markdown editor, each requirement citing the Lattice test or format it came from, plus the design and status of Lattice's own engine (`src/editor/markdown/engine/`), which replaced the vendored Open Knowledge editor. | Frozen. Kept as the clean-room record behind the Apache-2.0 relicense and no longer edited to track the code; its `Derived from:` citations resolve at commit `c44f285a`, and retired requirements are marked obsolete in place. |
| [`clean-room-provenance.md`](clean-room-provenance.md) | The record of the similarity (Dolos, copydetect) and provenance (ScanCode) scans run before the Apache-2.0 relicense: tools, settings, reference commit, scope, scores and the clean-room rules the rebuild followed. | Current. Historical record of the scans that cleared the relicense. |
| [`adr/`](adr/README.md) | Architecture decision records — dated reasoning, including decisions that have expired: [0001](adr/0001-project-history-timeline.md) Project History timeline, [0002](adr/0002-structured-markdown-crdt-evaluation.md) structured-Markdown CRDT evaluation (NO-GO), [0003](adr/0003-overleaf-stage-baseline.md) Overleaf stage baseline, [0004](adr/0004-open-documents-store.md) open-documents store. | Index at [`adr/README.md`](adr/README.md). |

`overleaf-integration-baseline.md` was split. Its durable half — provenance,
license boundary, protocol invariants, the upstream-reference procedure — is now
[`overleaf-protocol.md`](overleaf-protocol.md). Its dated half — the Stage -1
framing, the `f7515eca` baseline, the test and lint snapshots, and a
protected-file freeze that lapsed without ever being announced — is archived as
[`adr/0003-overleaf-stage-baseline.md`](adr/0003-overleaf-stage-baseline.md).

## Related documents outside `docs/`

| Path | Contents |
| --- | --- |
| [`../CODING_STANDARDS.md`](../CODING_STANDARDS.md) | Reviewer judgement no check enforces: transition ownership and performance-evidence comparability. |
| [`../THIRD_PARTY_NOTICES.md`](../THIRD_PARTY_NOTICES.md) | Attribution and license notes for vendored and bundled third-party code. |
| [`../LICENSE`](../LICENSE), [`../NOTICE`](../NOTICE) | Apache-2.0, with Trellis carved out under its own license. |
| [`../literature-worker/README.md`](../literature-worker/README.md) | Checking the public literature proxy Worker; its operation is in [`public-literature-service.md`](public-literature-service.md). |
| [GitHub Releases](https://github.com/lattice-writer/lattice/releases) | **The changelog.** There is no `CHANGELOG.md`; each tag's release notes are generated from the commit range. See [`release-process.md`](release-process.md#where-the-changelog-lives). |
