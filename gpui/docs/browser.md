# Browser panel

One of the features [the GPUI app](../README.md) has so far.

Opens the web links the Agent opens either in the default browser, as before, or in a Browser panel docked in the window beside the editor and the PDF, which keeps its sites' sign-ins in a website data store of its own.
Settings › Agent › Display › Open links in chooses between the two, and a chat link's own Open link in menu (Synara's) overrides the setting for that one link.
The idea and its first design came from a contribution to the Tauri app (lattice#1097); this is its native build, on macOS only (below).

## Where a link goes

The Agent's page asks the window to open a web link in two ways, and both end in `AgentSurface::open_link` (`agent/surface/invoke.rs`):

- Synara's own links post `synara:open-external` to the host (`src/app/use-synara-host.ts`), with `destination` set to `external` or `panel` when the writer picked one from the link's Open link in menu.
  Synara draws that menu, and sends a plain click on a link to the host with no destination, only for a host whose frame address carries `browserPanel=1`, which the Agent island asks for on macOS (`agent:open`'s `browserPanel`, `synaraEmbedUrl`'s `browserPanel`).
  The shared host hands the link to the island's bridge (`openLink`, posted as `agent:open-link`, read by `agent/surface/events.rs`); the Tauri app gives its host no `openLink`, so it opens the link in the system browser as before.
- The host's other links (`openUrl`, which the Tauri app's opener plugin serves) arrive as the island's `plugin:opener|open_url` request, with no destination of their own.

Only `http` and `https` links are taken; anything else is refused there, as before.
Settings › Providers (Synara's settings page, in the Settings dialog) opens its links in the system browser whatever the setting says, since the dialog stands over the window the panel would open in, and so does a project's Agent working behind another project's tab (`agent_flow/projects.rs`): the window's panel is the front project's.

The Agent panel and the Git workspace send the link to their window (`SurfaceEvent::OpenLink`), and the window decides where it opens (`shell/browser_flow.rs`): the link's own destination, else the setting, and the system browser wherever the panel is not offered.

## The panel

The panel is a window part (`shell/browser_flow.rs`) with a view of kind `browser`, a known view type (`shell/trellis_layout.rs`), so a saved layout keeps it where the writer left it.
The first time it opens it docks right of the documents, so the editor, the Browser and the PDF stand side by side (`home_of`, `shell/arrange.rs`); after that it comes back where it was, like every panel.
It resizes, tabs, floats, closes and reopens like the others, and the Panels menu's Browser row and the palette's Show or hide the Browser bring it back with the page it last showed.

Each window has one panel.
A link opens in the panel of the window whose Agent sent it; the Agent in a window of its own (`agent/window.rs`) still belongs to its project's window, so its links open there.
A second link loads in the same panel and brings it forward.
Like every island, the panel's page is let go once it has been hidden or closed for a while (`HIBERNATE_AFTER`), and showing the panel again loads the address it last showed, still signed in, since the sign-in is in the store, not in the page.

Its bar (`browser_panel/bar.rs`) has Back, Forward, Reload, the page's address, Open in Default Browser and Close.
Back and Forward follow WebKit's own history (`canGoBack`, `canGoForward`, `goBack`, `goForward`), which a page's script cannot replace, and the address is the page's own after each load.
The bar is drawn with the design system's tokens (`lattice_ui`'s icon buttons, the panel's surface and its hairline, the caption text role), and each control's label is its tooltip and its accessible name, in English and Chinese.

## Its website data

On macOS the panel's pages keep their cookies, local storage and caches in a WebKit website data store of their own, named by an identifier (`WKWebsiteDataStore dataStoreForIdentifier:`, macOS 14, the native app's minimum).
Lattice and Lattice Beta each have a fixed identifier (`browser_panel/store.rs`), so every window's panel shares one sign-in, and nothing is shared with any other web view: every island built from Lattice's own pages (the Agent, the HTML preview, boards, sheets, decks, Markdown and plugins' panels) runs in a store that keeps nothing (`with_incognito`), and the Overleaf sign-in keeps its own.
WebKit keeps the store in the app's own WebKit folder, `~/Library/WebKit/<bundle identifier>/WebsiteDataStore/<identifier>`, and it outlives quitting, relaunching and updating the app.

A scripted run (`--scenario`) uses an identifier derived from its `HOME`, so a run never reads or writes a writer's store, and a relaunch with the same `HOME` finds what the first launch kept.

Settings › Agent › Display › Clear website data empties the store: WebKit removes every kind of website data from it (`removeDataOfTypes:modifiedSince:`, through the same `dataStoreForIdentifier:`), whether a page has it open or not, and each panel showing a page loads it again, signed out (`clear_web_data`, `lattice-webview/src/island/web.rs`).

## Outside pages

The panel is an island, `lattice_webview::Island`, made for outside content (`Island::web`, `island/web.rs`) rather than from a bundle of Lattice's own pages:

- No bridge, IPC handler, island protocol, locale, sandbox or probe script: nothing of Lattice runs in its pages, and the host posts them nothing (`Island::deliver`).
- Only `http` and `https` load, with `about:`, `data:` and `blob:` for a page's own frames; `file:`, `javascript:` and the island protocol are refused.
- A link to any other scheme (`mailto:`, an app's own) is handed to the system's handler (`crate::opener`) instead, at most one a second, so a page cannot open apps in a loop.
- A popup (`window.open`, `target="_blank"`) is refused as a window and its address loads in the same panel, so a sign-in that opens one still signs in by its redirect; a popup that talks back to its opener cannot, since it replaced it.
- A download from the web is cancelled in the page and its address handed to the system's handler, which downloads it in the default browser; a file the page made itself (a `blob:` or `data:` download), which no other app could fetch, is saved in the Downloads folder and shown in the Finder.

An outside page has no bridge, so it relays none of the app's shortcuts while it holds the keyboard; a click outside the page gives them back.

## Above and below

The panel's page is drawn as every island's is: gpui-webview places its WKWebView between GPUI's base content and its overlay surface (gpui-fast's window composition), so the app's menus, popovers, tooltips, the command palette, dialogs and toasts, all drawn deferred, stay above the page wherever they overlap it.
The bar is GPUI's, above the page's area, so its own controls need nothing more.
The page steps aside while a panel is dragged, so the drop targets under it work, and hides when its panel is not drawn (a maximized neighbour, a zoomed group), as every island does ([Webview islands](../README.md#webview-islands)).

## Platforms

macOS only.
Its persistent store is WebKit's identifier store; on Windows and Linux, Wry keeps a web view's data only in a `WebContext`'s data folder, which the islands do not carry, so there the setting, its Settings search rows and the panel are not offered, and every link goes to the default browser.
The island kind itself builds on every platform but keeps nothing there.

## In the e2e scenario

The `browser` module (`scenario/e2e/browser.rs`, macOS) serves its pages from an HTTP server of its own on `127.0.0.1`, started and stopped by the module, and puts a stand-in in the system's place for links, downloads and the Finder (`opener::stand_in`).
It checks that Settings offers Open links in with the default browser chosen and that Settings search finds it; that, with the panel chosen, an Agent link opens in a Browser panel docked right of the editor and left of the PDF, kept in the saved layout, and a second link reuses it; that a link the writer sends to the default browser, a `mailto:` link and a download reach the stand-in; that a popup loads in the same panel; that the page has no bridge; that the bar's Back, Forward and Reload move the page; that closing and reopening the panel keep its address; that the command palette drawn over the page takes the pointer there (AppKit's own hit test); and that the test site's sign-in cookie is set.
Then `script/e2e` launches the app again with the same `HOME` (the `browser-relaunch` scenario), which finds the page still signed in, clears the store from Settings, checks the page is signed out, and deletes the store.
Its screenshots go to `LATTICE_E2E_SHOTS`: `browser-setting.png`, `browser-docked.png`, `browser-palette-over.png` and, after the relaunch, `browser-signed-in.png`.
