---
name: customize-lattice
display-name: Customize Lattice
short-description: Change Lattice's look and settings as the writer asks.
description: Changes Lattice's settings and window through app_map and app_change. Use when the writer asks to change the theme, a font or its size, an editor or compile setting, to remove, hide or bring back a button or the workspace switcher, or to recolor a region. In Chinese, 设置, 字号, 主题, 隐藏, 去掉, 改颜色, 自定义界面.
---

# Customize Lattice

`app_change` changes Lattice's own settings and window at once, and the writer can take each change back in Settings > Appearance > Interface.
Do it with the tools, never by editing settings files.

1. Call `app_map` with an `area` (`appearance`, `editor`, `builds`, `interface`, …) for the ids, values and who may change each.
2. Call `app_change` with `set` and the writer's request as `words`. One refused item refuses the whole call.
3. Check the picture it returns, when it returns one. If it is wrong, change again or `undo` the change's number.

An item marked user is the writer's to change: pass its id as `open`. Hiding a button only hides it: its command stays in the command palette and the menu bar.

## Examples

Bigger editor text: `app_change {"set": {"appearance.editorFontSize": 16}, "words": "…"}`.

Hide the Git and history buttons: `app_change {"set": {"titlebar.git": "hidden", "titlebar.history": "hidden"}, "words": "…"}`.

Warm Project tree in both themes: `app_change {"set": {"region.project_tree.light": "#f5efe6", "region.project_tree.dark": "#2b2623"}, "words": "…"}`.

Take change 3 back: `app_change {"undo": 3, "words": "…"}`. The default window: `app_change {"set": {"interface": "default"}, "words": "…"}`, only when asked.

"Workspace area" and "工作区" are `titlebar.workspaces`; "the symbols at the top right" are the `titlebar.*` buttons. When it is unclear which the writer means, change nothing and ask.

# Add a panel the writer asked for

When the writer wants something of their own in Lattice, such as a panel on the left or a button at the top right, write it as a panel with `panel_create`. The writer sees it at once and can remove it with `panel_remove`.

`panel_create {"id", "title", "place", "html", ...}` writes one page, `html`, shown in a sandboxed web view. `place` is `left`, `right` or `bottom`. Add `"button": true` for a title bar button that opens it. `panel_update` changes only the fields you name (and `files` adds or deletes extra files such as `app.js`); `panel_remove` takes it away.

The page reads Lattice through `window.lattice`, and only what you declared in the call:

- `lattice.read("app.build-status")` and `lattice.subscribe(topic, (value, error) => ...)`; `subscribe` calls back now and on every change.
- Topics, with the field that declares each: `project.context` (`project_read: ["context"]`), `project.bibliography` (`project_read: ["bibliography"]`), `app.build-status` (`app_read: ["build-status"]`), `app.agent-usage` (`app_read: ["agent-usage"]`, the usage the Agent already cached; it never refreshes anything).
- `network` lists the https origins the page may fetch; `secrets` names the secrets it may use. Ask for these only when the writer's request needs them: Lattice then asks the writer before the panel runs.
- Theme colors are CSS variables: `var(--panel)`, `var(--text)`, `var(--muted)`, `var(--line)`, `var(--accent)`, `var(--success)`, `var(--danger)`. Use them so the panel follows light and dark. Set text with `textContent`, not `innerHTML`.

The reply carries a picture of the window and the page's `console` lines (errors included). Read both: if the console has an error or the picture is wrong, call `panel_update` with a fixed `html` and check again before telling the writer it works.
