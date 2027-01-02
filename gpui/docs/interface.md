# Interface configuration

One of the features [the GPUI app](../README.md) has so far.

A writer-level configuration hides or shows any named place in the window and recolors its regions, in every window at once, and every change is visible and reversible in Settings › Appearance.
It has no Tauri counterpart.
An agent drives it through four tools (below); this page covers the configuration first.

## The interface map

`lattice_settings::interface::ANCHORS` names every place by a stable id, with whether it may be hidden:

- the title bar: `titlebar.project`, `.panels`, `.workspaces` (hidden until shown), `.search`, `.hidden_chips`, `.review` (hidden until shown), `.annotations`, `.overleaf`, `.git`, `.history`, `.mcp_clients`, and one `titlebar.plugin:<plugin>:<button>` for each button a plugin adds (hideable, and listed in Settings only while the plugin is on);
- the status bar: `status.position`, `.save`, `.annotations`, `.todos`, `.words`;
- panel headers: `panel.tools` (the header's tool buttons) and `panel.menu` (the ⋯ menu);
- regions, which are colored and never hidden: `region.titlebar`, `.project_tree`, `.papers`, `.agent`, `.editor` (named "Editor (including Visual)": its color is also the ground of the Markdown and LaTeX Visual pages, sent to them as `--editor-bg`), `.pdf_ground`;
- ways back, never hidden: `way.settings`, `way.palette`, `way.reset_interface`.

A place hidden until shown is recorded the other way round: showing it adds its id to the config's `shown` list (and a show in the change history before that list existed counts), so a config that only records hiding leaves it hidden for a writer who never touched it; Reset interface hides it again.

`interface/names.rs` gives each a name in English and Chinese.
An id the version does not know is kept in the file and shown as itself, but never hidden.

## The files

`interface.json` sits beside `settings.json` in the state folder and is read again within a second of an edit, as `settings.json` is.
Schema 1 holds `hidden`, a sorted list of ids, and `colors`, a map from a region to `light` and `dark` hex values.
A newer schema is refused, a color that is not hex is dropped, and a key this version does not know is written back as it was.
The writer's `hidden_titlebar_tools` stay in `settings.json`, so an earlier version and the Title bar tools switches keep working; the model reads and writes them through the same history.
`interface-history.json` keeps the last 200 changes across restarts: who made each (Settings, the menu bar, an edit to the file, or an agent by name), what it set, and the file's text before and after.
Nothing is read from a project folder.

## Hiding

`interface::is_hidden(id)` is what the title bar, status bar and panel skin ask.
The title bar's fit (`titlebar/fit.rs`) counts a hidden part as no width and no gap, so a narrow window still plans correctly; a hidden workspace switcher is never shown as a compact one, and a hidden search is absent rather than collapsed.
A hidden button's command stays in the command palette and the menu bar: Git status and commit, Track changes and Open project history are rows there, and workspaces switch from the palette whatever the switcher does.

## Colors

`LatticeTheme::set_regions` layers the picks over the palette (`Palette::with_regions`), so a theme, glass or appearance change keeps them.
Each pick is fitted with `lattice_theme::color::fit_contrast` against the region's text, so a color nobody can read on is moved until it can be; the PDF ground is kept apart from the page.

## Ways back

Settings (⌘,), the command palette and **View › Reset Interface** are never hidden, whatever the file says: `Interface::hidden` is false for any way back, any region and any unknown id.
**View › Default Interface for This Session** and holding Shift at launch (or `LATTICE_GPUI_DEFAULT_INTERFACE=1`) show the default interface until Lattice quits, without touching either file; Settings says so and offers Back to my interface.
Reset interface shows every place except the two hidden by default, which it hides again, and takes every color off as one change, with an Undo in the notice, and Undo last interface change takes back the latest change not yet taken back.
The list and both undos cover the settings an outside agent changed, too; a setting the writer or a later change has set since stays, and the notice names it.
Undoing the latest change restores the file's bytes exactly.

## Checked

`lattice-settings`'s `interface::rules_tests` generate 2000 seeded configurations and change sequences: any change then its undo restores the file byte for byte, and for every anchor and every config Settings, the command palette and Reset interface stay reachable.
The `interface` module of the e2e scenario (`scenario/e2e/interface.rs`) hides and shows items, recolors, undoes and resets in a narrow window, in light and dark and in English and Chinese.
`script/agent-live` (the `agent-live` scenario, `scenario/e2e/agent_live.rs`) asks the Agent panel, in Chinese and with a real model, to hide the Git and history buttons and the workspace switcher, then checks that the model hid those three and nothing else and that Undo Interface Change brings them back.
Each run is a real turn on the allowance of the provider the account running it is signed in to, so only a person runs it, never `script/e2e` or a pipeline; it needs a staged Synara runtime and keeps the account's own `HOME`, where that sign-in lives.

## What an agent can do

Lattice's own Agent panel calls `interface_map`, `interface_change`, `interface_undo` and `interface_reset` through the runtime's host tools (`docs/synara-runtime.md`, "Interface tools").
They go through `mcp/tools/interface.rs`, which refuses a whole call that names an id outside the map, a way back (`way.*`) to hide, a region to hide, or a color that is not `#rrggbb`; `interface/agent.rs` then applies it as one history entry under the name `Agent`.
A change answers with what it did and the writer sees it in Settings › Appearance › Changes with a Take back.

An outside agent (Claude Code, Codex) has `app_map` and `app_change` on the MCP host instead (`mcp/tools/app.rs`, performed by `shell/mcp_host/app_control.rs`), which reach the settings, this map and the compile.
What it may change is the catalog's to say (`lattice_settings::catalog`): every setting by id with what it takes and whether only the writer changes it, and a test fails when a setting of `settings.json` is neither listed nor excluded with why.
Its change of settings and places is one history entry with the writer's words; `lattice_settings::catalog`'s `agent.rs` orders the writes of making and taking back one, and `interface/change.rs` runs it on the app.
Taking it back puts `settings.json` back byte for byte while nothing else has written it; otherwise each setting goes back only if the writer has not chosen it since, with its `userSet` mark.
A `userSet` mark the change made stays while a later agent change of that setting (for the terminal, of any of its settings) is not taken back.
On macOS, where the window can be captured, the answer to a change carries a PNG of the whole window.
The `customize-lattice` skill tells the panel's agent which tool to call; an outside agent is told in the MCP `initialize` instructions.
