# Troubleshooting and FAQ

## Something went wrong

**The build fails and I don't see why.** Read the first problem in the build card; later ones often follow from it. Open **Log** for LaTeX's own words. Then try **Clean rebuild** from the command palette (`⌘K`), or `⇧`-click the build button. See [Building](building.md).

**"Missing LaTeX dependency" or a package not found.** BasicTeX doesn't include every package Overleaf has. Use the problem's **Install** button, or **Settings › TeX doctor › Install required tools**.

**A build can't find LaTeX at all.** Open **Settings › TeX doctor**. If it lists missing tools, install TeX from the Get started checklist or from [MacTeX](https://tug.org/mactex/), then reopen the project.

**A document builds only with Hide auxiliary files off.** Some packages (minted 2.x, for example) ignore TeX's output directory. Lattice builds such a document beside itself on its own; if it still fails, turn off **Settings › Editor & builds › Hide auxiliary files**. See [Auxiliary files](building.md#auxiliary-files).

**A Typst document doesn't build.** Open **Settings › Editor & builds › Typst support**: if it isn't installed, choose **Download**; if a download failed or an update left it behind, **Download again**. See [Typst documents](typst.md).

**Adding papers or looking up citations doesn't work.** These need the small `uv` tool. **Settings › TeX doctor** shows whether `uv` and `uvx` are there; **Install required tools** installs them.

**The Agent says it isn't signed in.** The panel shows which provider is missing a sign-in, for example "Claude is not authenticated". Sign in once in Terminal (`claude auth login` for Claude Code), then try again, or pick another provider under **Settings › Agent › Providers**.

![The Agent panel with a notice that Claude is not authenticated and a Provider settings button](images/en-agent-signin.webp)

**Overleaf stopped syncing.** Open **Settings › Overleaf**. If your session expired, choose **Reconnect to Overleaf**; if syncing is paused, **Resume syncing**. A file with conflict markers pauses sync for that file until you choose **Keep mine**, **Keep theirs** or **Keep both** on each marked spot.

**A panel is gone.** **Panels › Reset layout** brings every panel back. To undo a deleted workspace, use **Undo** in the notice right away.

**I lost text.** Open [History](history.md): every save, every Agent edit and every Overleaf change is there, and **Restore this file** puts a file back.

**Something else is wrong.** **Help › Report a Problem…** saves a redacted log you can attach to an issue, and opens [GitHub Issues](https://github.com/lattice-writer/lattice/issues) with your Lattice version and operating system filled in. **Settings › Logs** shows the log in the app, with **Export…**.

## FAQ

**How do I go back to an earlier version?** Lattice has no one-click way back, but every release stays on [GitHub Releases](https://github.com/lattice-writer/lattice/releases), so you can install the one you want over the current one. Your projects are ordinary files and aren't touched. Settings are kept: today every version reads the same settings file, but a later version may change that file's layout, and an older version then moves it aside as `settings.json.unreadable` and starts with defaults, so keep a copy of the folder if you need it. The Agent's own data may not open in an older version either.

1. **Mac, Apple silicon or Intel.** Before you go back, open **Settings › Editor & builds › App updates** and turn on **Pause automatic updates**; otherwise the older version updates itself again at its next launch (Lattice checks at launch and every hour). Quit Lattice. Download `Lattice-native_<version>_aarch64.dmg` (Apple silicon) or `Lattice-native_<version>_x64.dmg` (Intel) from the release you want, open it, and drag Lattice onto the Applications folder, choosing **Replace**. Don't go below 0.20.0: older releases are the classic app, which moves itself to the native app on a Mac. The pause only holds in versions that have the option; an older version without it updates itself, and you can only turn it off there by going back to a version that has it.
2. **Windows.** Quit Lattice, download `Lattice_<version>_windows-x64-experimental-setup.exe` from the release you want, and run it; it replaces the installed copy.
3. **Linux.** Quit Lattice, download `Lattice_<version>_amd64.AppImage` from the release you want, make it executable (`chmod +x`), and run that file instead of the newer one.

Windows and Linux builds never update themselves, so they stay on the version you installed. To catch up later on a Mac, turn **Pause automatic updates** off, or choose **Check for updates**, which works while it is on.

**Where is my paper stored?** In the folder you opened or created, as ordinary files. Lattice keeps what it adds (build files when you hide them, Overleaf conflict copies and the like) in the project's hidden `.research` folder and in its own app data, never in your `.tex` files.

**Do I need an AI subscription?** Only for the Agent and the proofreading tools. Everything else, including builds, citations, history and Overleaf sync, works without one. See [The Agent](agent.md).

**Do my co-authors need Lattice?** No. They keep working on Overleaf; see [Overleaf sync](overleaf.md).

**Can I go back to the classic app on my Mac?** No. Since 0.20.0 every Mac runs the native app; the classic app's data stays on your Mac, untouched. See [The native Lattice](getting-started.md#the-native-lattice).

**I use Windows or Linux.** Those builds are experimental and still run the classic app. On Windows the built-in Agent runs without a sandbox, and Lattice puts back any direct change it makes to a `.bib` file and asks you before keeping it; on Linux the built-in Agent's sandbox needs `bubblewrap`, FUSE (`fuse3`), unprivileged user namespaces and Linux 6.12 or later (or reduced isolation in Settings › Agent › Environment); without them the Agent runs without the sandbox, its panel says what is missing, and Lattice puts back its `.bib` changes at the end of each turn for you to keep or discard. Most of this guide applies, but labels and menus differ in places.

**Does Lattice work offline?** Yes, except for what needs the network: Overleaf sync, the Agent with a hosted model, looking up papers, the plugin and theme markets, and first-time downloads such as Typst support and Typst packages. On a Mac, when the website can't be reached, **Help › User Guide** opens the copy of this guide that comes with Lattice.
