// Pure helpers for scripts/ab-bench.mjs: scheduling, summary statistics,
// frame-sequence event detection and the repeat-agreement check. No app,
// no process and no clock is touched here, so Vitest covers all of it.

/**
 * Alternating A/B schedule: round 0 is the warm-up, and the first app of each
 * round flips so neither app always runs first (and benefits from, or pays
 * for, whatever the previous launch left in the page cache).
 * @returns {{round:number, warmup:boolean, order:("A"|"B")[]}[]}
 */
export function schedule(keptRuns, { warmupRounds = 1 } = {}) {
  // An even count lets each app go first equally often.
  if (!Number.isInteger(keptRuns) || keptRuns < 7 || keptRuns % 2 !== 0) {
    throw new Error(`need an even number of at least 7 (so 8 or more) kept runs per app, got ${keptRuns}`);
  }
  const rounds = [];
  for (let round = 0; round < warmupRounds + keptRuns; round += 1) {
    rounds.push({ round, warmup: round < warmupRounds, order: round % 2 === 0 ? ["A", "B"] : ["B", "A"] });
  }
  return rounds;
}

export function median(values) {
  if (values.length === 0) throw new Error("median of no values");
  const sorted = [...values].sort((a, b) => a - b);
  const mid = sorted.length >> 1;
  return sorted.length % 2 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
}

export function summarize(values) {
  return { n: values.length, median: median(values), min: Math.min(...values), max: Math.max(...values) };
}

/**
 * Two independent runs of the whole benchmark agree when their medians differ by at most `tolerance` of the larger one,
 * or by at most the absolute `floor`, for a metric whose clock cannot resolve a 10% step.
 */
export function repeatsAgree(medianOne, medianTwo, tolerance = 0.1, floor = 0) {
  const difference = Math.abs(medianOne - medianTwo);
  if (difference <= floor) return true;
  const larger = Math.max(Math.abs(medianOne), Math.abs(medianTwo));
  if (larger === 0) return true;
  return difference / larger <= tolerance;
}

/** ps reports CPU time in 10 ms ticks, so over the 60 s idle window one tick is 0.0167 percentage points; each run's median can sit one tick off, so two ticks covers the clock's rounding of a pair of runs. The 1e-9 keeps exactly two ticks inside despite float rounding. */
export const IDLE_CPU_FLOOR = (2 * 0.01 * 100) / 60 + 1e-9;

/**
 * Fraction of the pixels in `area` (a range of indexes into the frame) that
 * differ by more than 12 grey levels between two equally sized grey frames.
 */
function changedFraction(previous, current, { from = 0, to = previous.length } = {}) {
  if (previous.length !== current.length) throw new Error("frames differ in size");
  let changed = 0;
  for (let i = from; i < to; i += 1) if (Math.abs(previous[i] - current[i]) > 12) changed += 1;
  return changed / (to - from);
}

/** Below this fraction two frames count as the same screen: a text caret or a clock digit changes less. */
const SAME = 0.002;

/**
 * Reads a recording as the screen would show it: `frames[i]` is a grey frame
 * and `times[i]` its capture time in seconds. Only the pixels in `area` are
 * compared. Returns, as indexes into `frames`, the reference (the last frame
 * before `triggerTime`), the first frame that differs from it (the first
 * visible change), the window's last frame (last) and the frame at which the
 * screen reaches what it shows at the end of the step's window, `until`
 * (settled): the first frame from which every later frame in the window looks
 * the same as the last one. first, last and settled are null when there is no
 * such reading.
 *
 * Settled is the end state, not the first pause: a palette that closes and an
 * app that then takes a second to draw its result pause in between, and the
 * pause is not the result. So settled is null when the end state did not hold
 * for `stillSeconds` before the window ended (the screen was still moving),
 * and the step's window must be long enough for the result to arrive.
 * Screen capture may send frames only when the screen changes, so the end
 * state's hold runs to the window's end or to `recordedUntil`, the time the
 * recorder was stopped, whichever is earlier.
 *
 * `endFrame` is the screen at the window's end as a screenshot saw it, a
 * capture apart from the recording, scaled to the recording's frames. When it
 * differs from the window's last frame by `change` or more (screenDiffers),
 * the recording did not end on the screen's end state and settled is null.
 * In one run on the runner, the recordings of four native-app sessions in
 * sixteen showed a placeholder page from 0.25 s to the end of big.pdf's window,
 * while the screenshots showed the page. The same screen captured both ways
 * differed by 1% or less; that placeholder and the page differed by 17%.
 */
export function visualFrames(frames, times, triggerTime, { change = 0.02, stillSeconds = 0.5, until = Infinity, recordedUntil, area, endFrame } = {}) {
  if (frames.length !== times.length) throw new Error("frames and times differ in length");
  const start = times.findIndex((time) => time >= triggerTime);
  if (start < 0) return { reference: null, first: null, last: null, settled: null, screenDiffers: false };
  const reference = Math.max(0, start - 1);
  let end = start;
  while (end < frames.length && times[end] < until) end += 1;
  let first = start;
  while (first < end && changedFraction(frames[reference], frames[first], area) < change) first += 1;
  if (first === end) return { reference, first: null, last: null, settled: null, screenDiffers: false };
  const last = end - 1;
  const screenDiffers = endFrame !== undefined && changedFraction(frames[last], endFrame, area) >= change;
  let settled = last;
  while (settled > first && changedFraction(frames[settled - 1], frames[last], area) < SAME) settled -= 1;
  const heldUntil = Math.min(until, recordedUntil ?? times[last]);
  const held = heldUntil - times[settled] >= stillSeconds;
  return { reference, first, last, settled: held && !screenDiffers ? settled : null, screenDiffers };
}

/**
 * visualFrames' readings as times after `triggerTime`, in milliseconds.
 * Millisecond precision is bounded by the frame interval.
 */
export function visualEvents(frames, times, triggerTime, options = {}) {
  const { first, settled, screenDiffers } = visualFrames(frames, times, triggerTime, options);
  const after = (index) => (index === null ? null : (times[index] - triggerTime) * 1000);
  return { firstChangeMs: after(first), settledMs: after(settled), ...(screenDiffers ? { endScreenDiffers: true } : {}) };
}

/** Pids in `ps -o pid=` output. A snapshot taken just before launch names what was already running (the desktop session, the driver, the recorder), so only what the app started counts. */
export function pidSet(psRows) {
  return new Set(psRows.split("\n").map((line) => line.trim().split(/\s+/)[0]).filter((pid) => /^\d+$/.test(pid)));
}

/** Resident set of the processes in `ps -o pid=,rss=` rows (kilobytes) that are not in `excludePids`, in MiB. */
export function totalRssMb(psRows, excludePids = new Set()) {
  let kb = 0;
  for (const line of psRows.split("\n")) {
    const match = line.trim().match(/^(\d+)\s+(\d+)$/);
    if (match && !excludePids.has(match[1])) kb += Number(match[2]);
  }
  return kb / 1024;
}

/** `ps` TIME column (`[[dd-]hh:]mm:ss.ss` or `mm:ss.ss`) to seconds. */
export function psTimeSeconds(text) {
  const [days, rest] = text.includes("-") ? text.split("-") : ["0", text];
  const parts = rest.split(":").map(Number);
  let seconds = 0;
  for (const part of parts) seconds = seconds * 60 + part;
  return Number(days) * 86400 + seconds;
}

/** CPU percent of one core over `elapsedSeconds`, from before/after `pid time` rows; processes that exit or appear in between are ignored. */
export function cpuPercent(beforeRows, afterRows, elapsedSeconds, excludePids = new Set()) {
  const read = (rows) => {
    const map = new Map();
    for (const line of rows.split("\n")) {
      const match = line.trim().match(/^(\d+)\s+(\S+)$/);
      if (match && !excludePids.has(match[1])) map.set(match[1], psTimeSeconds(match[2]));
    }
    return map;
  };
  const before = read(beforeRows);
  let used = 0;
  for (const [pid, after] of read(afterRows)) if (before.has(pid)) used += Math.max(0, after - before.get(pid));
  return (used / elapsedSeconds) * 100;
}

// A process counts as the app's when it runs from the app bundle, is one of the WebKit services
// launchd runs for the app (they are not its children; `launchctl print pid/<app pid>` lists them),
// or descends from either, which takes in the Node sidecar's and the TeX tools' children.
// Other apps' web views and other tasks' TeX runs in the same account are therefore not counted.

/** The pids of the WebKit services listed by `launchctl print pid/<pid>`; services not running show pid 0. */
export function webkitServicePids(launchctlText) {
  const pids = [];
  for (const line of launchctlText.split("\n")) {
    const match = line.match(/^\s+(\d+)\s+-\s+com\.apple\.WebKit\./);
    if (match && match[1] !== "0") pids.push(match[1]);
  }
  return pids;
}

// The executable, named by its path inside the bundle ("Contents/MacOS/lattice-gpui",
// "Contents/Resources/synara-runtime/bin/node") so the app and its Node sidecar differ;
// anything else by its base name. The app path may hold spaces, hence the slice.
function processName(command, app) {
  if (command.startsWith(`${app}/`)) return command.slice(app.length + 1).split(/\s/)[0];
  return command.split(/\s+/)[0].split("/").slice(-1)[0];
}

/**
 * From `ps -ww -o pid=,ppid=,<value>=,command=` rows, the processes started after the
 * `before` snapshot that belong to the app at `app`: those running from its bundle or in
 * `services`, and their descendants. `text` is `pid value` rows for totalRssMb and
 * cpuPercent; `processes` names what was summed.
 */
export function appProcesses(psRows, before, app, services = new Set()) {
  const rows = [];
  for (const line of psRows.split("\n")) {
    const match = line.trim().match(/^(\d+)\s+(\d+)\s+(\S+)\s+(.*)$/);
    if (match && !before.has(match[1])) rows.push({ pid: match[1], ppid: match[2], value: match[3], command: match[4] });
  }
  const counted = new Set(rows.filter((r) => r.command.startsWith(`${app}/`) || services.has(r.pid)).map((r) => r.pid));
  for (let grew = true; grew;) {
    grew = false;
    for (const r of rows) if (!counted.has(r.pid) && counted.has(r.ppid)) { counted.add(r.pid); grew = true; }
  }
  const processes = rows.filter((r) => counted.has(r.pid)).map((r) => ({ pid: r.pid, value: r.value, command: processName(r.command, app) }));
  return { text: processes.map((p) => `${p.pid} ${p.value}`).join("\n"), processes };
}
