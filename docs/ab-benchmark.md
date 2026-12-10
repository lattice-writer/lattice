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
| Memory, working and idle | Resident memory of the processes the app started (WebContent, the Node sidecar, texlab, latexmk), after the last step and again after the 60 s idle window. A process snapshot taken just before launch excludes everything already running. Counted are the processes that run from the app bundle, the WebKit services launchd runs for the app (read from `launchctl print pid/<app pid>`, which needs no root) and their descendants, so other apps' web views, other tasks' TeX runs and macOS agents in the same account are not. Each sample stores the names and sizes it summed. |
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

## Light mode: run it in your own account

`run --light` needs no second account, no screen recording, no keystrokes and no sudo, so the crew can start it itself.
It measures:

- launch to the first window, timed from the window list, which needs no permission (a window of at least 300 by 200 points, owned by the app's process, on screen);
- working memory with the fixture project open, idle memory 60 s later and the idle CPU over those 60 s.
  Each release opens the project through its own launch binding, which needs no grant: the classic app reads `LATTICE_PROJECT`, the native app takes the project as its first argument (`open -a` reaches neither).
  So the launch row times a launch into the project, and the session stops unless the app's own state or log names the project afterwards.
  `large.md` and `big.pdf` stay with the full mode.

It does not measure cold start to settled, project open, Markdown, the large PDF or compile.
Those need the screen and a keystroke, so they wait for a session with Screen Recording, Accessibility and Automation granted (the full mode below).
There is no `purge`, so the launch time is a warm-cache launch, and the table says so. Each measured launch follows one unmeasured launch and stop of the same app, so the time does not depend on which app ran before it.

Each session deletes the app's state in the account (see below), so use an account whose Lattice data can be lost.
Both apps are launched directly with `HTTPS_PROXY` pointing at a port that refuses connections (and `NO_PROXY` for loopback, which the Node sidecar uses), so the updater cannot reach its feed and v0.16.19 does not update itself into the native app.
The run records each app's version and build at the start and stops if either changes.
A run that finishes with each app on its starting version shows only that no update was installed.
Both apps start from `/` with only what launchd gives an app (`HOME`, `USER`, a minimal `PATH`) plus the proxy, so the driver's own environment and secrets never reach them.
Both releases run signed in to whatever the account holds.
The classic app's sidecar starts the account's agent command-line tools with their sign-ins at launch, and macOS may show Keychain access prompts during an unattended run, so use an account whose owner agrees.
The classic app's memory rows include its Node agent sidecar (about 530 MiB in the first numbers) and any such tools it starts, so its memory depends on which agent tools the account has installed; the native app starts its sidecar only when the agent is used.
v0.16.19 and v0.20.13 have no switch that turns the providers off (the native app gets one in a later release), so the benchmark switches none off in either app.

The machine must be otherwise idle.
Other builds and test suites load the CPU and disk, and each sample stores `loadAverageAtStart` so a loaded session is visible.
Hold other heavy work on that computer for the run's length (about 30 minutes per run), and take the in-app lock from the crew's account for it: `scripts/inapp-lock --thread ab-bench hold 3600`, released afterwards with `scripts/inapp-lock --thread ab-bench release`.

```bash
node scripts/ab-bench.mjs fixture --dir ~/ab-fixture
node scripts/ab-bench.mjs run --light --a-app "<Lattice A.app>" --b-app "<Lattice B.app>" \
  --fixture ~/ab-fixture --out /Volumes/LatticeBuild/ab-bench/run1
node scripts/ab-bench.mjs run --light ... --out /Volumes/LatticeBuild/ab-bench/run2
node scripts/ab-bench.mjs compare run1/results.json run2/results.json
node scripts/ab-bench.mjs table run1/results.json sizes.json
```

Unpack the two releases first (`sizes` downloads and unpacks them) and clear quarantine: `xattr -dr com.apple.quarantine <app>`.
The window helper is compiled with `swiftc` into a temporary folder.
The run holds the display awake with `caffeinate` and stops the run, after stopping the app, when no window appears within 20 s, when the project did not open, or when a process of the app is still running 30 s after it was stopped.

## Full mode: a session with screen and keystroke access

The full run adds the screen-recorded visual metrics and the compile time.
It needs an account whose session can record the screen and type, so a person does one-time setup:

1. Create a standard macOS account of its own (`latticeab` by default) and log it in at the console, because the run records that desktop.
2. Add a sudoers line letting that account run `/usr/sbin/purge` without a password (cold starts).
3. Grant the app that starts the run (Terminal, for instance) Screen Recording, Accessibility and Automation of System Events in that account's Privacy & Security settings.
   Preflight sends one System Events request first, so the Automation prompt appears before any timed run.
4. Cut the account off from the network so v0.16.19 cannot update itself, or pass `--updates-disabled` and block the feed another way.
   On a Mac that must stay online, a `pf` rule loaded by an administrator does it: `echo 'block drop out quick on ! lo0 proto { tcp udp } user latticeab' | sudo pfctl -a com.apple/ab-bench -f -`, then `sudo pfctl -E` (keep the token).
   `proto { tcp udp }` is needed because pf ignores `user` for other protocols, and `on ! lo0` keeps the apps' loopback link to their sidecar.
   Remove it afterwards: `sudo pfctl -a com.apple/ab-bench -F all` and `sudo pfctl -X <token>`.
5. Stage the two apps, a checkout and the fixture in a folder the account can read (such as `/Users/Shared/ab-bench`), and start `run` (without `--light`) from a terminal in that account's console session, with `--out` on `/Volumes/LatticeBuild/ab-bench`.
   The run fails a session when a trigger exits non-zero and stops after the warm-up round when a step measured nothing, so a missing grant shows in minutes.

The same `compare` and `table` commands apply.
The machine must again be otherwise idle, and the in-app lock keeps only other in-app passes off it: take it from the crew's account with `scripts/inapp-lock --thread ab-bench hold 7200` and release it with `scripts/inapp-lock --thread ab-bench release`.

The run does one warm-up round and then 8 kept rounds (an even number of at least 7, so each app goes first equally often), and prints the median and the range.
The results record both apps' version and build, and are saved after every session, so a failed run keeps what it measured (`"complete": false`).
Add `--keep-raw` to keep the raw frame files.
`compare` and `table` refuse or flag a results file that is not `"complete": true`.
`compare` exits non-zero when two medians differ by more than 10% (idle CPU also passes when the medians differ by at most two ticks of `ps`'s 10 ms CPU time over the 60 s window, 0.033 percentage points, twice the clock's resolution of one tick), when a metric was measured in only one run, or when nothing was compared.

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

The light-mode numbers (launch to first window, memory, idle CPU) are added when two runs agree within 10%.
The screen-based metrics need the full mode above and are not in this table yet.
A build that is not released is measured with `--b-local DIR`, `DIR` being `gpui-bundle` output with its `Lattice-native_*` files.
