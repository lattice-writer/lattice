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
| Compile to PDF | From the build keystroke to the new modification time of `main.pdf`. |
| Memory | Resident memory of every process the lab user owns (WebContent, the Node sidecar, texlab, latexmk), after the last step. |
| Idle CPU | Cumulative CPU time of those processes over 60 s of doing nothing. |
| Installed size, DMG, update archive | `sizes`: the published release assets, unpacked. Installed size is on disk, in MiB; the other two are decimal MB. |

Frame times come from `ffmpeg` timestamps taken from the wall clock, so the trigger time and the frames share one clock.
Millisecond precision is bounded by the frame interval, 16.7 ms at 60 fps.
"First change" means the screen changed, not that the editor is ready, so the settled time is the better stand-in for "ready".

## Setting up a run

1. Use a Mac on power, in a separate macOS user (`latticetest` by default) that has screen-recording permission and passwordless `sudo purge`.
   The script refuses to run as anyone else, because it resets the app's data before every run.
2. Put two copies of the apps in that user's account: `Lattice A.app` (v0.16.19) and `Lattice B.app` (the native build).
   Both carry one bundle identifier, which the script checks, so run one at a time.
3. Turn updates off by going offline.
   Otherwise v0.16.19 updates itself into the native app.
   The script refuses to start while github.com is reachable unless you pass `--updates-disabled` and have blocked the update feed another way.
4. Prepare the fixture folder with the tutorial project (compile it once so `main.pdf` exists), then add the generated files:
   `node scripts/gen-perf-fixture.mjs <dir>` writes `large.md`, `code.md` and the TeX files, and you copy a large PDF of your own to `big.pdf`.
5. Keep recordings and downloads on the external volume, for example `--out /Volumes/LatticeBuild/ab-bench/run1`.

```bash
node scripts/ab-bench.mjs sizes --out sizes.json
node scripts/ab-bench.mjs run --a-app "$HOME/Lattice A.app" --b-app "$HOME/Lattice B.app" \
  --fixture ~/fixture --out /Volumes/LatticeBuild/ab-bench/run1 --updates-disabled
node scripts/ab-bench.mjs run ... --out /Volumes/LatticeBuild/ab-bench/run2
node scripts/ab-bench.mjs compare run1/results.json run2/results.json
node scripts/ab-bench.mjs table run1/results.json sizes.json
```

The run does one warm-up round and then at least 7 kept rounds, alternating which app goes first, and prints the median and the range.
`compare` exits non-zero when any two medians of the two runs differ by more than 10%.

## Scenario file

The default steps open files with `open -a`, and build with `⌘S`.
Two things differ between the apps and need checking on the first live run: whether `open -a <app> <folder>` opens a project in the classic app, and the shortcut that switches a Markdown file to Visual.
The Visual step has no default and is reported as not measured until `--scenario` supplies it.
A scenario file is a JSON array shaped like `DEFAULT_STEPS` in the script: an `id`, a `kind`, a `trigger` command with `{app}`, `{project}` and `{fixture}` filled in, and `waitSeconds`.

## First numbers

Sizes were measured by `sizes` on this commit against the published assets.
The newest published native release, v0.20.13, stands in for the current main build.

| | v0.16.19 | v0.20.13 native |
| --- | --- | --- |
| Installed size (MiB on disk) | 343 | 510 |
| DMG (MB) | 114.1 | 200.2 |
| Update archive (MB) | 116.3 | 176.9 |

The timed metrics have not been measured yet.
The Mac this was written on has no isolated macOS user and no passwordless `sudo`, and the script refuses to launch an app there.
The first timed table comes from running the commands above on the lab Mac.
