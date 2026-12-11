---
name: customize-lattice
display-name: Customize Lattice
short-description: Change Lattice's interface as the writer asks.
description: Hides, shows and recolors places of Lattice's window through the interface tools. Use when the writer asks to remove, hide or bring back a button, the workspace switcher, a status bar item or a panel header control, or to change a region's color, such as the Project tree. In Chinese, 隐藏, 去掉, 改颜色, 自定义界面.
---

# Customize Lattice's interface

The interface tools change Lattice's own window for the writer, at once and for every window, and each change can be taken back.
Do it with the tools, never by editing files: the writer sees the result immediately and finds every change listed in Settings > Appearance > Interface.

1. Call `interface_map`. It lists every place with its `id`, name, whether it is `hidden`, and whether it is `protected`; the regions with their light and dark colors; and the latest changes.
2. Call `interface_change` with ids from the map: `hide`, `show` and `colors` in one call. A refused id refuses the whole call.
3. Look at the picture it returns, when it returns one, and check that the window shows what the writer asked. If not, change again or call `interface_undo`.
4. Tell the writer what changed and that Settings > Appearance > Interface takes it back.

`interface_undo` takes back the latest change, whoever made it. `interface_reset` shows everything and removes every color: use it only when the writer asks for the default interface.

Settings, the command palette and Reset interface are protected and cannot be hidden, so the writer can always get back. Hiding a button only hides it: its command stays in the command palette and the menu bar.

## Examples

Hide the Git and history buttons: `interface_change {"hide": ["titlebar.git", "titlebar.history"]}`.

Remove the workspace area at the top left: `interface_change {"hide": ["titlebar.workspaces"]}`.

Color the Project tree warm in the light theme and dark brown in the dark theme: `interface_change {"colors": [{"region": "project_tree", "light": "#f5efe6", "dark": "#2b2623"}]}`. Give both sides, since the writer may use either theme; `"default"` gives a side back to the theme.

Bring a button back: `interface_change {"show": ["titlebar.git"]}`.

Names differ from what the writer says: "workspace area" and "工作区" are `titlebar.workspaces`; "the symbols at the top right" are the `titlebar.*` buttons. When it is unclear which the writer means, hide nothing and ask.
