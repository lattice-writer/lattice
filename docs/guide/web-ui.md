# Web UI and remote access

Lattice can serve a full workspace to a web browser — either locally on the same computer or from a headless Linux server through [Lattice-web-ui](https://github.com/lattice-writer/lattice-web-ui) so you can edit, compile and review papers from a laptop, tablet or phone.

![How Lattice Web UI serves a headless Linux instance to your browser](images/diagram-web-ui.svg)

## Run Lattice on a Linux server

On a Linux workstation or server with no desktop session, the Lattice AppImage can run headlessly behind a reverse proxy or [Lattice-web-ui](https://github.com/lattice-writer/lattice-web-ui). Your paper files, TeX Live installation and Git history stay on the server; your browser connects to them over HTTPS.

1. Start Lattice under a virtual display (`Xvfb`) with `--browser-host --headless`:

```bash
xvfb-run -a ./Lattice_*.AppImage --browser-host --headless
```

2. If a reverse proxy or gateway serves Lattice at a public address, pass `--browser-public-origin` (repeatable) so Lattice accepts requests from that exact origin:

```bash
xvfb-run -a ./Lattice_*.AppImage \
  --browser-host --headless \
  --browser-public-origin https://lattice.example.com
```

3. Put an authenticated gateway — such as [Lattice-web-ui](https://github.com/lattice-writer/lattice-web-ui) — in front of the loopback port so only you can reach it.

> [!IMPORTANT]
> When you pass `--browser-public-origin`, your reverse proxy or gateway's sign-in is the only gate in front of Lattice. Never expose the loopback port directly to the public internet without authentication.

> [!NOTE]
> If you start `--browser-host --headless` without a display, Lattice prints a message asking you to run it under `Xvfb` and exits immediately instead of hanging.

## Open from a Mac with the Lattice-web-ui plugin

If you run Lattice on a remote Linux server and also use Lattice on your Mac, install the **Lattice-web-ui** plugin from **Settings › Plugins › Browse**. It adds two commands to the command palette (`⌘K`):

- **Lattice-web-ui: Set workspace address…** — saves your remote server's URL (including any path prefix).
- **Lattice-web-ui: Open workspace** — opens that saved address straight in your browser.

## Open in browser locally

In the classic desktop app, **Open in browser** hands the current workspace to your default browser over the local loopback bridge (`127.0.0.1`). When you return the workspace or close the browser tab, it opens back in the desktop window without losing your place. Launching with `--browser-host` alone (without `--headless`) starts the browser host without opening a desktop window.

## How headless mode behaves

Headless mode is designed for a single browser tab rather than multiple desktop windows:

| Feature | Behavior in `--browser-host --headless` |
| --- | --- |
| **Opening projects** | Every project opens inside the same browser tab (**Open in this window**). |
| **Links & dialogs** | External links open in the browser; confirmation and message dialogs render inside the tab. |
| **Compiling & Git** | Runs directly on the Linux host using the server's TeX Live and Git. |
| **Desktop-only pickers** | System folder pickers, **Import files…**, **Show in file manager**, and Overleaf's native sign-in window refuse with a clear message instead of opening on the hidden display. |

> [!TIP]
> To edit a project on a headless Linux server, open it by path or clone it with Git in the server's terminal. You can also connect [Overleaf sync](overleaf.md#sync-through-git) via Overleaf's git bridge when a native sign-in window isn't available.
