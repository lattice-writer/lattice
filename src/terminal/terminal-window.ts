/**
 * This window's terminals (one store, see terminal-sessions.ts) and the
 * actions the Terminal panel's header, menu and close offer. Loaded with the
 * panel, never before.
 */
import { i18n, joinList } from "../i18n";
import { msg } from "@lingui/core/macro";
import { confirmAction } from "../app-utils";
import { showError, showNotice } from "../app/notify";
import type { TrellisController } from "../trellis/trellis-controller";
import { tauriTerminalBackend } from "./terminal-backend";
import { createXtermScreen, type XtermScreen } from "./terminal-screen";
import { TerminalSessions } from "./terminal-sessions";

export const terminals = new TerminalSessions<XtermScreen>(tauriTerminalBackend, createXtermScreen);

let followed: TrellisController | null = null;
let unfollow: (() => void) | null = null;

/**
 * Keep the terminals to the window's project, from the panel's first mount
 * on: a switch to another project ends the last one's shells even while the
 * panel is not mounted. The last shell exiting by itself (`exit`, ⌃D) closes
 * the panel, mounted or not; ⌃` then brings it back with a fresh terminal.
 */
export function followProject(controller: TrellisController) {
  if (followed === controller) return;
  unfollow?.();
  followed = controller;
  const sync = () => terminals.setProject(controller.app.get().projectRoot);
  const unsubscribe = controller.app.subscribe(sync);
  // Forced past the panel's close guard: it asks about running shells, and none is left.
  const unlisten = terminals.onLastExit(() => {
    if (controller.ws?.view("terminal")) void controller.ws.close("terminal", { force: true });
  });
  unfollow = () => {
    unsubscribe();
    unlisten();
  };
  sync();
}

/**
 * Ask before stopping what runs in `keys` (every terminal by default), and
 * say what that is. True when nothing runs or the writer agreed.
 */
async function confirmStopping(keys?: readonly number[]): Promise<boolean> {
  const running = await terminals.running(keys);
  if (!running.length) return true;
  const name = joinList([...new Set(running.filter(Boolean))]);
  const several = (keys?.length ?? terminals.get().sessions.length) > 1;
  return confirmAction({
    title: i18n._(several ? msg`Close the terminals?` : msg`Close the terminal?`),
    message: name
      ? i18n._(msg`${name} is still running. Closing stops it.`)
      : i18n._(msg`A command is still running. Closing stops it.`),
    confirmLabel: i18n._(msg`Close`),
    destructive: true,
  });
}

export function openTerminal() {
  terminals.open();
}

/** Close one tab, asking first when a command still runs in it. */
export async function closeTerminal(key: number) {
  if (await confirmStopping([key])) terminals.close(key);
}

/** ⌘W in the Terminal panel: close the tab in front, as its ×. False when no tab is open. */
export function closeActiveTerminal(): boolean {
  const { active } = terminals.get();
  if (active === null) return false;
  void closeTerminal(active);
  return true;
}

/**
 * The Terminal panel is closing (its tab's ×, the panel menu): end every
 * shell, asking first when a command still runs. False keeps the panel.
 */
export async function closeAllTerminals(): Promise<boolean> {
  if (!(await confirmStopping())) return false;
  terminals.endAll();
  return true;
}

function activeScreen(): XtermScreen | null {
  const { sessions, active } = terminals.get();
  return sessions.find((session) => session.key === active)?.screen ?? null;
}

export function clearActiveTerminal() {
  activeScreen()?.clear();
}

/** What the window's shells are running now, by command name ("" when unnamed): what a project switch stops. */
export const runningTerminalCommands = () => terminals.running();

/** The panel's find field, opened from the menu as ⌘F opens it. */
export const findRequests = new Set<() => void>();
export function findInActiveTerminal() {
  for (const request of findRequests) request();
}

/**
 * Run project file `relative` in its own terminal tab and bring the Terminal
 * panel up. `command` is the writer's own, else the file's default. The tab
 * starts before the panel shows, so the panel finds a terminal and opens none.
 */
export async function runFileInTerminal(controller: TrellisController, relative: string, command: string | null) {
  followProject(controller);
  const running = terminals.runFile(relative, command);
  controller.showPanel("terminal");
  const result = await running;
  if (result.kind === "busy") {
    const { name } = result;
    showNotice(i18n._(msg`${name} is still running in its terminal. Stop it first.`), i18n._(msg`Run`));
  } else if (result.kind === "failed") {
    showError(result.message, i18n._(msg`Run`));
  }
}

/** Stop the run of `relative`: ⌃C into its terminal. */
export function stopFileRun(relative: string) {
  terminals.stopRun(relative);
}
