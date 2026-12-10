# A/B benchmark: Lattice v0.16.19 against the native Mac build

`scripts/ab-bench.mjs` compares two builds of the app from the outside, the way a person uses them.
A is the classic v0.16.19 release, published on November 17.
B is the native Mac build, from a local bundle or a published `Lattice-native_*` release.
It reads no counters from inside either app, so the same script works on both.

It is separate from the real-window lab (`scripts/perf-lab.mjs`), which instruments one build with the `perf-lab` Cargo feature.
Use the lab for frame rates and input latency inside a build you are changing.
Use this script for numbers that cross two releases.

## What it measures

| Metric | How |
| --- | --- |
| Cold start to first window | A 60 fps screen recording. The time from the launch command to the first frame that differs from the screen just before it, and to the first still period of 0.5 s. |
| Open a project to the editor's first frame | The same recording, from the command that opens the fixture project. |
| Open Markdown, source and Visual | The same recording, with `large.md` opened and then switched to Visual. |
| Open a large PDF | The same recording, with `big.pdf`. |
| Compile to PDF | Open `main.tex`, then type a space and press `⌘S` in one script (both apps autosave after 1.2 s, so a later `⌘S` would race a second build), and time to the last write of `main.pdf` (no change for 2 s). |
| Memory, working and idle | Resident memory of the processes the app started (WebContent, the Node sidecar, texlab, latexmk), after the last step and again after the 60 s idle window. A process snapshot taken just before launch excludes the desktop session, the driver and the recorder, and only processes that run from the app bundle, are WebKit services or are TeX tools count, so macOS agents such as System Events and Spotlight's indexer do not. Each sample stores the names and sizes it summed. |
| Idle CPU | CPU time of those processes over 60 s of doing nothing, with the recorder already stopped. |
| Installed size, DMG, update archive | `sizes`: the release assets (or a local folder of `gpui-bundle` output), unpacked. Installed size is on disk, in MiB; the other two are decimal MB. |

Frame times are absolute capture times from ffmpeg's `showinfo` log, taken with `-copyts` from the wall clock, so they share a clock with each step's trigger.
The recording itself is raw grey frames, because Matroska and MP4 cannot hold timestamps that large.
`run` fails when the first frame is not near the wall clock or when the recorder exits early; its ffmpeg log sits beside the recording.
Each step's events are read only inside that step's window.
Millisecond precision is bounded by the frame interval, 16.7 ms at 60 fps.
When a window ends at least 0.5 s after its last change and the recorder was still running, it counts as settled even if capture sent no later frame.
"First change" means the screen changed, not that the editor is ready, so the settled time is the better stand-in for "ready".

Each session first deletes the app's state under both `app.leo1oel.researchwriter` (the shared bundle identifier) and `app.leo1oel.lattice` (where the native app keeps its settings, runtime copy and caches), and fails if any of it is still there.

## Setting up a run

One-time setup, which needs an administrator:

1. Create a standard macOS account of its own (`latticeab` by default; not `latticetest`, which perf-lab keeps logged out).
   Log it in at the console, because the run records that desktop.
2. Add a sudoers line letting that account run `/usr/sbin/purge` without a password.
3. In System Settings, Privacy & Security, grant the app that will start the run (Terminal, or whichever terminal the captain opens in the lab session) Screen Recording (ffmpeg records the screen as its child), Accessibility and Automation of System Events (the keystrokes).
   Permissions belong to that app, not to `ffmpeg` or `osascript`.
   The script's preflight sends one System Events request first, so the Automation prompt appears before any timed run; accept it.
4. The crew stages everything in a folder every account can read, `/Users/Shared/ab-bench`: `Lattice A.app` (v0.16.19) and `Lattice B.app` (the native build) unpacked from the release assets with their quarantine flag cleared (`xattr -dr com.apple.quarantine`), a checkout of this repository, the fixture and an output folder.
   The captain does not copy anything.
   Both carry one bundle identifier, which the script checks, so only one runs at a time.
5. Cut the lab account off from the network.
   Otherwise v0.16.19 updates itself into the native app.
   On a Mac that must stay online for other work, a `pf` rule that blocks only that account does it, loaded by an administrator (the crew has no sudo, so this is the captain's step beside the sudoers line).
   The rule names `proto { tcp udp }` because pf ignores `user` for other protocols, and `on ! lo0` because both apps reach their Node sidecar over 127.0.0.1:
   `echo 'block drop out quick on ! lo0 proto { tcp udp } user latticeab' | sudo pfctl -a com.apple/ab-bench -f -`, then `sudo pfctl -E` (keep the token it prints).
   It goes into its own anchor under `com.apple/`, so the rest of the ruleset stays as it is; never load it with a plain `pfctl -f`, which replaces the main rules.
   After the run, remove it with `sudo pfctl -a com.apple/ab-bench -F all` and `sudo pfctl -X <token>`.
   The script's own check runs as the lab account, so that rule satisfies it.
   The script refuses to start while github.com is reachable from the account unless you pass `--updates-disabled` and have blocked the update feed another way.

Then the run itself.
The machine must be otherwise idle for the run's length (about an hour): other builds or test suites would load the CPU and disk and end up in the medians.
The in-app lock keeps only other in-app passes off, so the crew asks the first mate to hold other heavy work on that computer, and each sample stores `loadAverageAtStart` so a loaded session is visible.
Starting `run` is the captain's one step, because it must happen inside the lab account's console session (the recorder and the keystrokes need that desktop, and the crew cannot enter it).
The crew prepares the exact command; the captain pastes it into a terminal in that session.
The crew does the rest: the fixture, `compare` and `table`.

1. From the crew's own account, not the lab account (the lock file belongs to the account that first used it), take the in-app lock so no other session runs: `scripts/inapp-lock --thread ab-bench hold 7200`.
   Release it afterwards with `scripts/inapp-lock --thread ab-bench release`.
2. Make the fixture in an empty folder: `node scripts/ab-bench.mjs fixture --dir /Users/Shared/ab-bench/fixture`.
   It copies the tutorial project (`src-tauri/templates/tutorial`, with its `neurips.sty`), adds `large.md` from `scripts/gen-perf-fixture.mjs` and that generator's 200-page `reference.pdf` as `big.pdf`, and compiles `main.pdf`.
   Every lab therefore measures the same files.
3. Run twice, with recordings and results on the external build volume, which ignores file ownership so the lab account can write it; the project copy for each session stays on the internal disk:

```bash
node scripts/ab-bench.mjs run --a-app "/Users/Shared/ab-bench/Lattice A.app" --b-app "/Users/Shared/ab-bench/Lattice B.app" \
  --fixture /Users/Shared/ab-bench/fixture --out /Volumes/LatticeBuild/ab-bench/run1
node scripts/ab-bench.mjs run ... --out /Volumes/LatticeBuild/ab-bench/run2
node scripts/ab-bench.mjs compare run1/results.json run2/results.json
node scripts/ab-bench.mjs table run1/results.json sizes.json
```

`run` holds the display awake with `caffeinate`, fails a session when a trigger exits non-zero, and stops after the warm-up round when a step that has a trigger measured nothing, so a missing grant shows in minutes rather than after the whole run.
The run does one warm-up round and then 8 kept rounds (an even number of at least 7, so each app goes first equally often), and prints the median and the range.
The results record both apps' version and build, and are saved after every session, so a failed run keeps what it measured (`"complete": false`).
Add `--updates-disabled` only when the update feed is blocked some other way while the machine is online, and `--keep-raw` to keep the raw frame files.
`compare` and `table` refuse or flag a results file that is not `"complete": true`.
`compare` exits non-zero when two medians differ by more than 10%, when a metric was measured in only one run, or when nothing was compared.

## Scenario file

The default steps open files with `open -a`, and build with `⌘S`.
Two things differ between the apps and need checking on the first live run: whether `open -a <app> <folder>` opens a project in the classic app, and the shortcut that switches a Markdown file to Visual.
The Visual step has no default and is reported as not measured until `--scenario` supplies it.
A scenario file is a JSON array shaped like `DEFAULT_STEPS` in the script: an `id`, a `kind`, a `trigger` command with `{app}`, `{project}` and `{fixture}` filled in, and `waitSeconds`; a file step also has `watch`, `prepare` and `quietSeconds`.

## Sizes

Measured on 2026-12-09 with `node scripts/ab-bench.mjs sizes --a v0.16.19 --b v0.20.13`, from the published release assets.

| | v0.16.19 | v0.20.13 native |
| --- | --- | --- |
| Installed size (MiB on disk) | 343 | 510 |
| DMG (MB) | 114.1 | 200.2 |
| Update archive (MB) | 116.3 | 176.9 |

The timed metrics are not in this table yet.
They need the lab setup above, and are added when the first two runs agree within 10%.
A build that is not released is measured with `--b-local DIR`, `DIR` being `gpui-bundle` output with its `Lattice-native_*` files.
