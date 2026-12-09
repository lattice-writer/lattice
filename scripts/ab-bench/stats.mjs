// Pure helpers for scripts/ab-bench.mjs: scheduling, summary statistics,
// frame-sequence event detection and the repeat-agreement check. No app,
// no process and no clock is touched here, so node --test covers all of it.

/**
 * Alternating A/B schedule: round 0 is the warm-up, and the first app of each
 * round flips so neither app always runs first (and benefits from, or pays
 * for, whatever the previous launch left in the page cache).
 * @returns {{round:number, warmup:boolean, order:("A"|"B")[]}[]}
 */
export function schedule(keptRuns, { warmupRounds = 1 } = {}) {
  if (!Number.isInteger(keptRuns) || keptRuns < 7) {
    throw new Error(`need at least 7 kept runs per app, got ${keptRuns}`);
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

/** Two independent runs of the whole benchmark agree when their medians differ by at most `tolerance` of the larger one. */
export function repeatsAgree(medianOne, medianTwo, tolerance = 0.1) {
  const larger = Math.max(Math.abs(medianOne), Math.abs(medianTwo));
  if (larger === 0) return true;
  return Math.abs(medianOne - medianTwo) / larger <= tolerance;
}

/**
 * Fraction of pixels that differ by more than `threshold` between two equally
 * sized grey frames.
 */
export function changedFraction(previous, current, threshold = 12) {
  if (previous.length !== current.length) throw new Error("frames differ in size");
  let changed = 0;
  for (let i = 0; i < previous.length; i += 1) if (Math.abs(previous[i] - current[i]) > threshold) changed += 1;
  return changed / previous.length;
}

/**
 * Reads a recording as the screen would show it: `frames[i]` is a grey frame
 * and `times[i]` its capture time in seconds. Returns when the screen first
 * differs from the frame at `triggerTime` (the first visible change) and when
 * it then holds still for `stillSeconds` (settled). Both are measured from
 * `triggerTime`, in milliseconds, and are null when the recording never gets
 * there. Millisecond precision is bounded by the frame interval.
 */
export function visualEvents(frames, times, triggerTime, { change = 0.02, stillSeconds = 0.5 } = {}) {
  if (frames.length !== times.length) throw new Error("frames and times differ in length");
  const start = times.findIndex((time) => time >= triggerTime);
  if (start < 0) return { firstChangeMs: null, settledMs: null };
  const reference = frames[Math.max(0, start - 1)];
  let firstChange = null;
  let lastMove = null;
  for (let i = start; i < frames.length; i += 1) {
    if (firstChange === null) {
      if (changedFraction(reference, frames[i]) >= change) {
        firstChange = times[i];
        lastMove = times[i];
      }
      continue;
    }
    if (changedFraction(frames[i - 1], frames[i]) >= 0.002) lastMove = times[i];
    else if (times[i] - lastMove >= stillSeconds) {
      return { firstChangeMs: (firstChange - triggerTime) * 1000, settledMs: (lastMove - triggerTime) * 1000 };
    }
  }
  return { firstChangeMs: firstChange === null ? null : (firstChange - triggerTime) * 1000, settledMs: null };
}

/** Resident set of every process whose owner is the lab user, from `ps -o pid=,rss=` rows (kilobytes), in MB. */
export function totalRssMb(psRows) {
  let kb = 0;
  for (const line of psRows.split("\n")) {
    const match = line.trim().match(/^(\d+)\s+(\d+)$/);
    if (match) kb += Number(match[2]);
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
export function cpuPercent(beforeRows, afterRows, elapsedSeconds) {
  const read = (rows) => {
    const map = new Map();
    for (const line of rows.split("\n")) {
      const match = line.trim().match(/^(\d+)\s+(\S+)$/);
      if (match) map.set(match[1], psTimeSeconds(match[2]));
    }
    return map;
  };
  const before = read(beforeRows);
  let used = 0;
  for (const [pid, after] of read(afterRows)) if (before.has(pid)) used += Math.max(0, after - before.get(pid));
  return (used / elapsedSeconds) * 100;
}
