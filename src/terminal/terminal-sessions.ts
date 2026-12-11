/**
 * The window's terminals: one shell per tab, in the project folder, kept
 * apart from the panel that shows them.
 *
 * The panel can unmount while its shells run (a named workspace without a
 * Terminal panel, a layout reset), and mounting again shows the same
 * terminals with their scrollback, so the sessions live here, one store per
 * window, rather than in React state. A shell ends only when its tab is
 * closed, the Terminal panel is closed, or the window's project changes; the
 * host ends the rest (a reload, the window closing, quitting; see
 * src-tauri/lattice-core/src/terminal.rs).
 *
 * The store knows nothing of xterm.js or of Tauri: it is handed a backend and
 * a way to make a terminal's screen, so its rules are tested with fakes.
 *
 * A tab can also belong to a code file: Run opens it named for the file, types
 * the file's command into the shell once its prompt shows (so conda, venv and
 * pyenv apply as they do by hand) and reuses the tab for the file's next run.
 */
import { setRunningFiles } from "./run-state";

/** The host side of one window's terminals (terminal-backend.ts). */
export type TerminalBackend = {
  open: (request: {
    projectRoot: string;
    cols: number;
    rows: number;
    onOutput: (data: Uint8Array) => void;
    /** The shell ended by itself: its exit code, or null when a signal ended it. */
    onExit: (code: number | null) => void;
  }) => Promise<{ id: number; shell: string }>;
  write: (id: number, data: string) => Promise<void>;
  /** The line that runs project file `relative` in terminal `id`, quoted for its shell and ended by Return. */
  runLine: (id: number, relative: string, command: string | null) => Promise<string>;
  resize: (id: number, cols: number, rows: number) => Promise<void>;
  /** The window has drawn `bytes` more output (flow control). */
  ack: (id: number, bytes: number) => Promise<void>;
  /** What closing the terminal would stop ("latexmk", "" when unnamed), or null at the prompt. */
  runningCommand: (id: number) => Promise<string | null>;
  close: (id: number) => Promise<void>;
};

/** A terminal's screen (terminal-screen.ts): xterm.js in an element of its own. */
export type TerminalScreen = {
  /** The element the screen draws in; the panel moves it into place. */
  element: HTMLElement;
  cols: () => number;
  rows: () => number;
  /** Draw shell output; `done` once it is on screen. */
  write: (data: Uint8Array, done: () => void) => void;
  /** A line from Lattice itself, not the shell (dimmed). */
  note: (text: string) => void;
  onInput: (listener: (data: string) => void) => void;
  onResize: (listener: (cols: number, rows: number) => void) => void;
  dispose: () => void;
};

export type TerminalSession<S extends TerminalScreen = TerminalScreen> = {
  /** The tab's own id; the host's id arrives once the shell has started. */
  key: number;
  /** Shown as "Terminal {number}" until renamed. */
  number: number;
  name: string | null;
  /** The project file whose runs this tab is for (Run), or null for a plain terminal. */
  file: string | null;
  /** The shell's program ("zsh"), once started. */
  shell: string;
  screen: S;
  /** "running", or how it stopped: the shell exited (code), or never started (message). */
  state: { kind: "starting" | "running" } | { kind: "exited"; code: number | null } | { kind: "failed"; message: string };
};

type Snapshot<S extends TerminalScreen> = { sessions: readonly TerminalSession<S>[]; active: number | null };

/** Output the window draws before it tells the host (see `ack`). */
const ACK_EVERY = 64 * 1024;

/** A run of a file: its command is waiting for the prompt (`typed` null), or was typed at that time. */
type Run = { typed: number | null; seenBusy: boolean };

type Internal<S extends TerminalScreen> = {
  session: TerminalSession<S>; id: number | null; queued: string[]; drawn: number; closed: boolean;
  run: Run | null;
  /** When the shell last drew something, and whether it has drawn at all (its prompt, once it starts). */
  lastOutput: number;
  drewOutput: boolean;
};

/** What Run answers. */
export type RunResult =
  | { kind: "started" }
  /** The file's tab is still running something (its name). */
  | { kind: "busy"; name: string }
  | { kind: "no-project" }
  /** Stop, or closing the tab, ended the run before its command was typed. */
  | { kind: "cancelled" }
  | { kind: "failed"; message: string };

/** How long a typed command is assumed to be starting before the shell's foreground job has to show it. */
const STARTING_MS = 1500;
/** How long the shell may take to show its prompt before the command is typed anyway. */
const PROMPT_WAIT_MS = 8000;
/** How long the screen holds still before the shell counts as at its prompt. */
const STILL_MS = 250;
const POLL_MS = 100;
const RUN_WATCH_MS = 300;

const fileName = (path: string) => path.split("/").pop() ?? path;

export class TerminalSessions<S extends TerminalScreen = TerminalScreen> {
  private items: Internal<S>[] = [];
  private snapshot: Snapshot<S> = { sessions: [], active: null };
  private listeners = new Set<() => void>();
  private lastExitListeners = new Set<() => void>();
  private nextKey = 1;
  private root = "";
  private watching: ReturnType<typeof setInterval> | null = null;

  constructor(
    private readonly backend: TerminalBackend,
    private readonly createScreen: () => S,
  ) {}

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  };

  get = () => this.snapshot;

  /**
   * The last terminal's shell exited cleanly (`exit`, ⌃D) and took its tab
   * with it, so none is left: the panel closes. Closing the last tab by hand
   * does not call this; that panel waits for the writer.
   */
  onLastExit = (listener: () => void) => {
    this.lastExitListeners.add(listener);
    return () => { this.lastExitListeners.delete(listener); };
  };

  /** The project the terminals run in. Another project ends every terminal of the last one. */
  get projectRoot() {
    return this.root;
  }

  setProject(root: string) {
    if (root === this.root) return;
    this.endAll();
    this.root = root;
  }

  /** Start a terminal in the project folder and make it the active tab; `file` makes it the tab of that file's runs. */
  open(options: { file?: string; name?: string } = {}): TerminalSession<S> | null {
    if (!this.root) return null;
    const used = new Set(this.items.map(({ session }) => session.number));
    let number = 1;
    while (used.has(number)) number += 1;
    const screen = this.createScreen();
    const session: TerminalSession<S> = {
      key: this.nextKey++, number, name: options.name ?? null, file: options.file ?? null, shell: "", screen, state: { kind: "starting" },
    };
    const item: Internal<S> = { session, id: null, queued: [], drawn: 0, closed: false, run: null, lastOutput: Date.now(), drewOutput: false };
    this.items.push(item);
    this.publish(session.key);
    const root = this.root;
    screen.onInput((data) => {
      if (item.id === null) item.queued.push(data);
      else void this.backend.write(item.id, data).catch(() => {});
    });
    screen.onResize((cols, rows) => {
      if (item.id !== null) void this.backend.resize(item.id, cols, rows).catch(() => {});
    });
    void this.backend.open({
      projectRoot: root,
      cols: screen.cols(),
      rows: screen.rows(),
      onOutput: (data) => {
        if (item.closed) return;
        item.lastOutput = Date.now();
        item.drewOutput = true;
        screen.write(data, () => {
          item.drawn += data.byteLength;
          if (item.drawn < ACK_EVERY || item.id === null) return;
          void this.backend.ack(item.id, item.drawn).catch(() => {});
          item.drawn = 0;
        });
      },
      onExit: (code) => this.exited(item, code),
    }).then(({ id, shell }) => {
      if (item.closed || root !== this.root) {
        void this.backend.close(id).catch(() => {});
        return;
      }
      item.id = id;
      // Output drawn before the id arrived could not be acknowledged. Say so
      // now: past 2 MB unacknowledged the host stops reading the shell, so no
      // further packet would come along to carry this ack.
      if (item.drawn > 0) {
        void this.backend.ack(id, item.drawn).catch(() => {});
        item.drawn = 0;
      }
      if (item.session.state.kind !== "starting") {
        this.update(item, { shell });
        item.queued.length = 0;
        return;
      }
      this.update(item, { shell, state: { kind: "running" } });
      // The size may have changed while the shell started (the panel laid out).
      void this.backend.resize(id, screen.cols(), screen.rows()).catch(() => {});
      for (const data of item.queued.splice(0)) void this.backend.write(id, data).catch(() => {});
    }, (reason: unknown) => {
      if (item.closed) return;
      this.update(item, { state: { kind: "failed", message: reason instanceof Error ? reason.message : String(reason) } });
    });
    return session;
  }

  /**
   * Run project file `relative` in its own tab: the tab of its last run if
   * that shell is still free, else a new one named for the file. `command` is
   * the writer's own, else the file's default.
   */
  async runFile(relative: string, command: string | null): Promise<RunResult> {
    if (!this.root) return { kind: "no-project" };
    // A tab whose shell has ended keeps its output as a plain tab; the run opens a fresh one.
    for (const item of this.items) {
      if (item.session.file === relative && item.session.state.kind !== "starting" && item.session.state.kind !== "running") {
        item.run = null;
        this.update(item, { file: null });
      }
    }
    let item = this.items.find(({ session }) => session.file === relative);
    if (item) {
      if (await this.busy(item)) return { kind: "busy", name: fileName(relative) };
      // The tab may have closed while it was asked.
      if (item.closed) return { kind: "cancelled" };
      item.drewOutput = true;
      this.publish(item.session.key);
    } else {
      const session = this.open({ file: relative, name: fileName(relative) });
      item = this.items.find((candidate) => candidate.session === session || candidate.session.key === session?.key);
      if (!item) return { kind: "no-project" };
    }
    const target = item;
    // Counts as running at once, so the button reads Stop while the shell starts up.
    target.run = { typed: null, seenBusy: false };
    this.watchRuns();
    this.syncRunning();
    if (!(await this.awaitPrompt(target)) || target.run === null || target.id === null) {
      target.run = null;
      this.syncRunning();
      return { kind: "cancelled" };
    }
    const id = target.id;
    let line: string;
    try {
      line = await this.backend.runLine(id, relative, command);
    } catch (reason) {
      target.run = null;
      this.syncRunning();
      return { kind: "failed", message: reason instanceof Error ? reason.message : String(reason) };
    }
    // Stop may have cancelled the run while its line was made.
    if (target.closed || target.run === null) return { kind: "cancelled" };
    target.run = { typed: Date.now(), seenBusy: false };
    try {
      await this.backend.write(id, line);
    } catch (reason) {
      target.run = null;
      this.syncRunning();
      return { kind: "failed", message: reason instanceof Error ? reason.message : String(reason) };
    }
    return { kind: "started" };
  }

  /** Stop the run of `relative`: cancel its command if it is not typed yet, else interrupt it (⌃C). */
  stopRun(relative: string) {
    const item = this.items.find(({ session }) => session.file === relative);
    if (!item?.run) return;
    if (item.run.typed === null || item.id === null) {
      item.run = null;
      this.syncRunning();
      return;
    }
    void this.backend.write(item.id, "\x03").catch(() => {});
  }

  /** Whether a tab has a run waiting or going, or its shell has a foreground job. */
  private async busy(item: Internal<S>): Promise<boolean> {
    if (item.run) return true;
    if (item.id === null) return false;
    return (await this.backend.runningCommand(item.id).catch(() => null)) !== null;
  }

  /** Wait until the tab's shell shows its prompt (quiet, and no foreground job); false when the run was cancelled or the shell is gone. */
  private async awaitPrompt(item: Internal<S>): Promise<boolean> {
    const started = Date.now();
    for (;;) {
      await new Promise((resolve) => setTimeout(resolve, POLL_MS));
      if (item.closed || item.run === null) return false;
      const { state } = item.session;
      if (state.kind !== "starting" && state.kind !== "running") return false;
      if (Date.now() - started > PROMPT_WAIT_MS) return item.id !== null;
      if (item.id === null || !item.drewOutput || Date.now() - item.lastOutput < STILL_MS) continue;
      if ((await this.backend.runningCommand(item.id).catch(() => null)) === null) return true;
    }
  }

  /** The files whose runs are going, read by the Run button. */
  private syncRunning() {
    setRunningFiles(this.items.filter(({ run, session }) => run && session.file).map(({ session }) => session.file!));
  }

  /** While a run is going, notice when its command ends (the shell's foreground job goes), so the button reads Run again. */
  private watchRuns() {
    if (this.watching) return;
    this.watching = setInterval(() => {
      void this.checkRuns();
    }, RUN_WATCH_MS);
  }

  private async checkRuns() {
    const typed = this.items.filter((item) => item.run?.typed != null && item.id !== null);
    await Promise.all(typed.map(async (item) => {
      const run = item.run;
      if (!run || item.id === null) return;
      const busy = (await this.backend.runningCommand(item.id).catch(() => null)) !== null;
      if (item.run !== run) return;
      if (busy) run.seenBusy = true;
      else if (run.seenBusy || Date.now() - run.typed! > STARTING_MS) item.run = null;
    }));
    this.syncRunning();
    if (!this.items.some(({ run }) => run) && this.watching) {
      clearInterval(this.watching);
      this.watching = null;
    }
  }

  select(key: number) {
    if (this.items.some(({ session }) => session.key === key)) this.publish(key);
  }

  rename(key: number, name: string) {
    const item = this.items.find(({ session }) => session.key === key);
    const trimmed = name.trim();
    if (item) this.update(item, { name: trimmed || null });
  }

  /** What closing these terminals would stop, by command name ("" when unnamed). */
  async running(keys: readonly number[] = this.items.map(({ session }) => session.key)): Promise<string[]> {
    const ids = this.items.filter(({ session, id }) => keys.includes(session.key) && id !== null).map(({ id }) => id!);
    const answers = await Promise.all(ids.map((id) => this.backend.runningCommand(id).catch(() => null)));
    return answers.filter((answer): answer is string => answer !== null);
  }

  /** Close one tab, ending its shell. */
  close(key: number) {
    const index = this.items.findIndex(({ session }) => session.key === key);
    if (index < 0) return;
    const [item] = this.items.splice(index, 1);
    this.end(item);
    const active = this.snapshot.active === key
      ? (this.items[index] ?? this.items[index - 1])?.session.key ?? null
      : this.snapshot.active;
    this.publish(active);
  }

  /** Close every tab, ending every shell. */
  endAll() {
    if (!this.items.length) return;
    for (const item of this.items.splice(0)) this.end(item);
    this.publish(null);
  }

  private end(item: Internal<S>) {
    item.closed = true;
    item.run = null;
    if (item.id !== null) void this.backend.close(item.id).catch(() => {});
    item.session.screen.dispose();
  }

  /**
   * The shell exited by itself (`exit`, ⌃D): a clean exit closes its tab, as
   * closing it would; any other keeps the tab and says how it ended, so a
   * profile that fails at once does not just vanish. The last tab going
   * this way closes the panel too (`onLastExit`).
   */
  private exited(item: Internal<S>, code: number | null) {
    if (item.closed) return;
    if (code === 0) {
      this.close(item.session.key);
      if (!this.items.length) for (const listener of [...this.lastExitListeners]) listener();
      return;
    }
    this.update(item, { state: { kind: "exited", code } });
  }

  private update(item: Internal<S>, patch: Partial<TerminalSession<S>>) {
    item.session = { ...item.session, ...patch };
    this.publish(this.snapshot.active);
  }

  private publish(active: number | null) {
    const sessions = this.items.map(({ session }) => session);
    this.syncRunning();
    this.snapshot = { sessions, active: sessions.some((session) => session.key === active) ? active : sessions.at(-1)?.key ?? null };
    for (const listener of [...this.listeners]) listener();
  }
}
