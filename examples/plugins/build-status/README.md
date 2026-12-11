# Build status

A reference plugin with a panel and a title bar button, and no process. The
panel is the page `panel/index.html`; it asks Lattice for `app.build-status`
through `window.lattice`, which answers because the manifest declares
`app-read = ["build-status"]` and the writer granted it when turning the
plugin on.

It reaches no network and reads nothing else. Edit `panel/index.html` in a
folder install and the open panel reloads when you save.
