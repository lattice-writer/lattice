# Named workspaces

One of the features [the GPUI app](../README.md) has so far.

Keeps named workspaces, shared by every project (a dot while the project's layout differs; "+", rename in place, save, revert, duplicate, move, delete with undo), the Writing, Reading and Bibliography presets and focus mode over them, and each project's own layout, restored when it opens again.

The switch's raised plate slides from the workspace left to the one chosen, in the moderate tier (it jumps with reduced motion), as the Tauri app's sliding pill does.
A tab pressed and moved 4px along the track is dragged: it takes the place of each tab whose middle the pointer passes, the order saved as it goes, drawn at 70% with the grabbing hand, and the press switches nothing.
The project's workspace is the track's one tab stop: ← and → (round the ends), Home and End switch workspaces and take the keyboard along, F2 renames, and ⇧F10 opens the workspace's menu under its tab.
The rename field holds at most 24 characters, cutting what is typed or pasted to the room left before it goes in (the input's `max_length`, as the Tauri field's `maxLength`), so ⌘Z undoes a cut paste as one step; a name another workspace has stays in editing, ringed as invalid with "Name already used" until the next keystroke, and the keyboard goes back to the tab when the field closes.

The `workspace_switch` e2e module (`scenario/e2e/workspace_switch.rs`), with the platform's own pointer and key events: a tab dragged past its neighbour's middle taking its place without switching; → End Home ← switching and taking the keyboard along, ← going round from the first; F2 renaming, a 30-character paste keeping its first 24 and ⌘Z and ⌘⇧Z undoing and redoing it, a taken name staying in editing marked, and Escape giving the keyboard back to the tab; and ⇧F10 opening the workspace's menu.

## Opening a `.tex` file from Finder

Double-clicking a `.tex` file, or Open With › Lattice, opens it in its project: the window that shows or holds the project comes forward with the file in front, else a window with no project takes it, else a new window opens.
The bundle declares a LaTeX document type (Editor, default rank) under `org.tug.tex`, `public.tex` and `edu.uo.texshop.tex`, since macOS has no single type for `.tex`, and imports `org.tug.tex` (conforming to `public.plain-text`) for a Mac whose TeX distribution does not declare it (`infoPlist` in `scripts/gpui-bundle.mjs`).
macOS does not let an app take the default for itself: the writer chooses Lattice once, in Get Info › Open with › Change All.
The system's open-URLs event (`Application::on_open_urls`) is queued from its callback and read on the app's thread (`open_request.rs`); on a cold start it arrives with the launch, so a launch given a file does not also reopen the last project.
The first command-line argument may be a folder or a file; a file is handled as the open-URLs event handles it, so Windows and Linux can use the same entry when they move to this app.
The project folder is the one the Tauri app picks (`resolve_open_target` in lattice-core: the nearest existing project, the `% !TEX root` or `subfiles` main document's folder, the including document's folder, else the file's folder).
A folder Lattice should not adopt unasked (home, Desktop, Downloads, Documents, a drive root, the temporary folder) is asked about first: Open this folder, or Choose another folder (`shell/open_target.rs`).

The `open_file` e2e module (`scenario/e2e/open_file.rs`) hands a `file://` URL to that path inside the temporary folder and checks the question, then the file open in the window already showing the project with no second window.
The launch leg, LaunchServices starting the packaged app with the file, is a manual release step on the Mac mini: `open -a Lattice some.tex` with no Lattice running opens the file's project and not the last one.

## Opening a project for an agent

The MCP tool `open_project` opens a project by name or folder.
The bridge starts a Lattice that is not running with `open -g -a <its own app> --args --quiet-launch`, only for this call and only while Settings' MCP switch is on (`lattice-mcp` `bridge_launch.rs` and `launch.rs`).
It holds a lock while it starts and never runs `open` for a running app, because macOS turns that into a Dock click, which reopens the last project.
A quiet launch starts the MCP host with no window, no activation, no reopened project and no welcome screen (`main.rs`); a later Dock click behaves as it does with every window closed.
`lattice-mcp` `open_project.rs` decides the folder, and `shell/mcp_host/open_project.rs` loads the project first and then puts its window behind the front one, leaving it the least recently used window.
The window is never full screen, and a detached PDF or Agent window the project restores stays behind with it (`shell::leave_behind`).
The app is started with a bare environment, so the calling agent's keys and provider addresses do not become Lattice's.
Unlike a `.tex` file opened from Finder, a shared folder is refused outright, since nobody may be there to answer a question.

The release check is `node scripts/gpui-open-project-check.mjs "<path>/Lattice Beta.app"` on the Mac mini, with a bundle from `scripts/gpui-bundle.mjs`: it makes the calls over SSH and checks the front app, the windows and the switch.
