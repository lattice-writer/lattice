/**
 * The outline a text selection is painted as: the PDF reader's rules
 * (gpui/crates/lattice-gpui/src/pdf/selection_shape.rs) over boxes a browser
 * laid out. One even block with room around the text, rounded, rows that
 * stack joined into one.
 *
 * Plain geometry with no imports, so another app can carry this folder as it
 * is; measure.ts reads the boxes from a page.
 *
 * One rule holds at every step: nothing that joins or pads the selected boxes
 * may reach the middle of an unselected one, so the shape shows what copying
 * takes.
 */

export type Rect = { left: number; right: number; top: number; bottom: number };

/** Selected content on one line: a run of text, or a box that counts whole. */
export type SelectedBox = Rect & {
  /** Boxes of one block on one line make one row. */
  block: unknown;
  /** The block's font size and line height, in px. */
  em: number;
  pitch: number;
  /** An inline formula or one of its symbols, a chip: the row covers all of it, not a text's height about its middle. */
  whole?: boolean;
  /** The sideways scroller's visible part, which nothing of the row may leave. */
  clip?: Rect | null;
};

export type ShapeOptions = {
  /** The body's font size in px, which the corners and the gaps are measured in. */
  em: number;
  /** Room left and right, above and below, and the outer corner's radius; all in ems. Inner corners take half. */
  padX?: number;
  padY?: number;
  radius?: number;
  /** The deepest space closed between one row and the next below it, in ems. */
  lineGap?: number;
};

/** The height of a glyph's box, in ems, as the PDF's text is read. */
const GLYPH_EM = 1.05;
/** Sides that differ by less than this, in ems, are evened out. */
const ALIGN = 0.4;

type Row = Rect & { em: number; pitch: number; block: unknown; clip: Rect | null };

const overlapAcross = (a: Rect, b: Rect) => Math.min(a.right, b.right) - Math.max(a.left, b.left);
const overlapDown = (a: Rect, b: Rect) => Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);

/** Whether `rect` stays out of the middle of every unselected box. */
function clear(rect: Rect, unselected: readonly Rect[]): boolean {
  return !unselected.some((glyph) => {
    const x = (glyph.right - glyph.left) * 0.3;
    const y = (glyph.bottom - glyph.top) * 0.3;
    const core = { left: glyph.left + x, right: glyph.right - x, top: glyph.top + y, bottom: glyph.bottom - y };
    return overlapAcross(rect, core) > 0 && overlapDown(rect, core) > 0;
  });
}

const union = (a: Rect, b: Rect): Rect => ({
  left: Math.min(a.left, b.left),
  right: Math.max(a.right, b.right),
  top: Math.min(a.top, b.top),
  bottom: Math.max(a.bottom, b.bottom),
});

const middle = (rect: Rect) => (rect.top + rect.bottom) / 2;

/**
 * One row per block and line, split where unselected content lies between, and
 * a glyph's height about the line's middle however tall the browser's boxes are.
 */
function rowsOf(boxes: readonly SelectedBox[], unselected: readonly Rect[]): Row[] {
  const lines: SelectedBox[][] = [];
  const onLine = (a: Rect, b: Rect) => middle(a) > b.top && middle(a) < b.bottom && middle(b) > a.top && middle(b) < a.bottom;
  for (const box of [...boxes].sort((a, b) => middle(a) - middle(b) || a.left - b.left)) {
    if (box.right - box.left < 0.5 || box.bottom - box.top < 0.5) continue;
    const line = lines.find((other) => other[0]!.block === box.block && other.some((member) => onLine(box, member)));
    if (line) line.push(box);
    else lines.push([box]);
  }
  const rows: Row[] = [];
  for (const line of lines) {
    // Text sets the line's middle; a whole box may hang below or reach above it.
    const text = line.find((box) => !box.whole) ?? line[0]!;
    const centre = middle(text);
    const half = (GLYPH_EM / 2) * text.em;
    let row: Row | null = null;
    for (const box of [...line].sort((a, b) => a.left - b.left)) {
      const next: Row = {
        left: box.left,
        right: box.right,
        top: box.whole ? Math.min(box.top, centre - half) : centre - half,
        bottom: box.whole ? Math.max(box.bottom, centre + half) : centre + half,
        em: text.em,
        pitch: text.pitch,
        block: text.block,
        clip: box.clip ?? null,
      };
      if (row) {
        const joined: Rect = union(row, next);
        if (clear(joined, unselected)) {
          Object.assign(row, joined);
          continue;
        }
        rows.push(row);
      }
      row = next;
    }
    rows.push(row!);
  }
  return rows.sort((a, b) => middle(a) - middle(b) || a.left - b.left);
}

/**
 * Room around each row: the full padding, or most of the space to an
 * unselected box on that side. Above and below it is also kept to the line's
 * leading, since the lines there are not measured.
 */
function pad(rows: Row[], padX: number, padY: number, unselected: readonly Rect[]) {
  for (const row of rows) {
    let left = padX * row.em;
    let right = left;
    let top = Math.min(padY * row.em, 0.75 * Math.max(0, row.pitch - GLYPH_EM * row.em));
    let bottom = top;
    for (const glyph of unselected) {
      const height = glyph.bottom - glyph.top;
      // A box reaches a little past its letters above and below.
      const y0 = glyph.top + 0.1 * height;
      const y1 = glyph.bottom - 0.1 * height;
      const x = (glyph.left + glyph.right) / 2;
      const y = middle(glyph);
      if (overlapDown(row, glyph) > 0.25 * height) {
        if (x < row.left) left = Math.min(left, 0.75 * Math.max(0, row.left - glyph.right));
        else if (x > row.right) right = Math.min(right, 0.75 * Math.max(0, glyph.left - row.right));
      }
      if (overlapAcross(row, glyph) > 0) {
        if (y < row.top) top = Math.min(top, 0.75 * Math.max(0, row.top - y1));
        else if (y > row.bottom) bottom = Math.min(bottom, 0.75 * Math.max(0, y0 - row.bottom));
      }
    }
    const padded = { left: row.left - left, right: row.right + right, top: row.top - top, bottom: row.bottom + bottom };
    // A box off a corner is beside no side.
    if (clear(padded, unselected)) Object.assign(row, padded);
  }
}

/**
 * Even out sides that differ by a little, so stacked rows share one edge
 * instead of stepping. Repeated while anything moves: a row widened to its
 * neighbour's edge passes that edge on, though no side ever moves further than
 * ALIGN from where it started.
 */
function align(rows: Row[], lineGap: number, em: number, unselected: readonly Rect[]) {
  const start = rows.map((row) => ({ left: row.left, right: row.right }));
  for (let moved = true; moved; ) {
    moved = false;
    for (const [index, row] of rows.entries()) {
      const from = start[index]!;
      for (const other of rows) {
        if (row === other || overlapDown(row, other) < -lineGap * em) continue;
        const wider = { left: row.left, right: row.right, top: row.top, bottom: row.bottom };
        if (other.left < row.left && from.left - other.left <= ALIGN * row.em) wider.left = other.left;
        if (other.right > row.right && other.right - from.right <= ALIGN * row.em) wider.right = other.right;
        if ((wider.left === row.left && wider.right === row.right) || !clear(wider, unselected)) continue;
        Object.assign(row, wider);
        moved = true;
      }
    }
  }
}

/** What closes the space under each row down to the next one, where the two stand over one another. */
function bridges(rows: readonly Row[], lineGap: number, unselected: readonly Rect[]): Rect[] {
  const out: Rect[] = [];
  for (const upper of rows) {
    const under = rows.filter((row) => overlapAcross(row, upper) > 0 && row.bottom > upper.bottom + 0.5 * upper.em);
    if (!under.length) continue;
    // The next row only: a bridge past a short line would cover it. That line
    // counts even where it stands clear of this one sideways.
    const next = Math.min(...rows.filter((row) => under.includes(row) || middle(row) > upper.bottom).map((row) => row.top));
    for (const lower of under) {
      const em = Math.min(upper.em, lower.em);
      const gap = lower.top - upper.bottom;
      if (lower.top > next + 0.3 * em || gap <= 0 || gap > lineGap * em) continue;
      // A scroller bounds a row sideways only: the space between two rows is outside it.
      const clips = [upper.clip, lower.clip].filter((clip) => clip !== null);
      const bridge = {
        left: Math.max(upper.left, lower.left, ...clips.map((clip) => clip.left)),
        right: Math.min(upper.right, lower.right, ...clips.map((clip) => clip.right)),
        top: upper.bottom,
        bottom: lower.top,
      };
      // Across a wide space only a wide bridge reads as one shape.
      if (gap > 0.65 * em && bridge.right - bridge.left < Math.max(3 * em, 2.2 * gap)) continue;
      if (bridge.right > bridge.left && clear(bridge, unselected)) out.push(bridge);
    }
  }
  return out;
}

/** `rect` cut to `clip`, or null where nothing of it is left. */
export function within(rect: Rect, clip: Rect | null | undefined): Rect | null {
  if (!clip) return rect;
  const cut = { left: Math.max(rect.left, clip.left), right: Math.min(rect.right, clip.right), top: Math.max(rect.top, clip.top), bottom: Math.min(rect.bottom, clip.bottom) };
  return cut.right > cut.left && cut.bottom > cut.top ? cut : null;
}

/** The sorted sides of `rects`, ones a hair apart taken as one. */
function cutsOf(rects: readonly Rect[], sides: (rect: Rect) => number[]): number[] {
  const cuts = rects.flatMap(sides).sort((a, b) => a - b);
  return cuts.filter((cut, i) => i === 0 || cut - cuts[i - 1]! >= 0.01);
}

const number = (value: number) => Math.round(value * 100) / 100;

/** A rectilinear outline with its corners rounded, as SVG path data. */
function rounded(points: [number, number][], radius: number): string {
  const corners = points.flatMap(([x, y], i) => {
    const [px, py] = points[(i + points.length - 1) % points.length]!;
    const [nx, ny] = points[(i + 1) % points.length]!;
    const turn = (x - px) * (ny - y) - (y - py) * (nx - x);
    // The outline's first point can lie midway along a side.
    if (turn === 0) return [];
    const into = Math.hypot(x - px, y - py);
    const out = Math.hypot(nx - x, ny - y);
    const r = Math.min(turn > 0 ? radius : radius / 2, into / 2, out / 2);
    const before = `${number(x - ((x - px) / into) * r)} ${number(y - ((y - py) / into) * r)}`;
    const after = `${number(x + ((nx - x) / out) * r)} ${number(y + ((ny - y) / out) * r)}`;
    return [{ before, at: `${number(x)} ${number(y)}`, after }];
  });
  // eslint-disable-next-line lingui/no-unlocalized-strings -- SVG path commands
  return `${corners.map((c, i) => `${i ? "L" : "M"}${c.before}Q${c.at} ${c.after}`).join("")}Z`;
}

/**
 * The union of `rects` as closed outlines. Outlines never overlap; one inside
 * another is a hole, so the path is filled by the even-odd rule.
 */
function outline(rects: readonly Rect[], radius: number): string {
  // The plane cut at every side into cells, each in or out of the union.
  const xs = cutsOf(rects, (r) => [r.left, r.right]);
  const ys = cutsOf(rects, (r) => [r.top, r.bottom]);
  const columns = xs.length - 1;
  const rows = ys.length - 1;
  if (columns < 1 || rows < 1) return "";
  const filled = new Uint8Array(columns * rows);
  const index = (cuts: number[], at: number) => {
    let low = 0;
    let high = cuts.length;
    while (low < high) {
      const mid = (low + high) >> 1;
      if (cuts[mid]! < at - 0.009) low = mid + 1;
      else high = mid;
    }
    return low;
  };
  for (const rect of rects) {
    const left = index(xs, rect.left);
    const right = Math.min(index(xs, rect.right), columns);
    for (let row = index(ys, rect.top), end = Math.min(index(ys, rect.bottom), rows); row < end; row++) filled.fill(1, row * columns + left, row * columns + right);
  }
  const inside = (column: number, row: number) => column >= 0 && row >= 0 && column < columns && row < rows && filled[row * columns + column] === 1;
  // The cell sides where in meets out, each directed with the inside on its
  // right on screen. A point is its column and row in one number.
  const stride = columns + 1;
  const edges = new Map<number, number[]>();
  const edge = (from: number, to: number) => {
    const ways = edges.get(from);
    if (ways) ways.push(to);
    else edges.set(from, [to]);
  };
  for (let row = 0; row < rows; row++) {
    for (let column = 0; column < columns; column++) {
      if (!inside(column, row)) continue;
      const at = row * stride + column;
      if (!inside(column, row - 1)) edge(at, at + 1);
      if (!inside(column + 1, row)) edge(at + 1, at + stride + 1);
      if (!inside(column, row + 1)) edge(at + stride + 1, at + stride);
      if (!inside(column - 1, row)) edge(at + stride, at);
    }
  }
  const direction = (from: number, to: number): [number, number] => [
    Math.sign((to % stride) - (from % stride)),
    Math.sign(Math.floor(to / stride) - Math.floor(from / stride)),
  ];
  let path = "";
  for (let next = edges.keys().next(); !next.done; next = edges.keys().next()) {
    const start = next.value;
    let at = start;
    let heading: [number, number] = [0, 0];
    const turns: [number, number][] = [];
    for (let ways = edges.get(at); ways; ways = edges.get(at)) {
      // Where two cells touch at a corner, turn right, round the one being traced.
      const [dx, dy] = heading;
      const right = ways.findIndex((to) => {
        const [x, y] = direction(at, to);
        return x === -dy && y === dx;
      });
      const [to] = ways.splice(Math.max(0, right), 1);
      if (!ways.length) edges.delete(at);
      const way = direction(at, to!);
      if (way[0] !== dx || way[1] !== dy) turns.push([xs[at % stride]!, ys[Math.floor(at / stride)]!]);
      at = to!;
      heading = way;
      if (at === start) break;
    }
    path += rounded(turns, radius);
  }
  return path;
}

/**
 * The SVG path, to be filled by the even-odd rule, that shows `boxes` as
 * selected among `unselected` content: at least the unselected glyph beside
 * each end of the selection, and anything unselected lying between its rows.
 */
export function selectionPath(boxes: readonly SelectedBox[], unselected: readonly Rect[], options: ShapeOptions): string {
  const { em, padX = 0.22, padY = 0.18, radius = 0.3, lineGap = 1.65 } = options;
  const rows = rowsOf(boxes, unselected);
  pad(rows, padX, padY, unselected);
  align(rows, lineGap, em, unselected);
  const rects = rows.flatMap((row) => within(row, row.clip) ?? []);
  return outline([...rects, ...bridges(rows, lineGap, unselected)], radius * em);
}
