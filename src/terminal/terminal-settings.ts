/**
 * Settings › Terminal: how the terminal draws, which shell it starts and how
 * it behaves, kept in localStorage and shared by every window. The fields,
 * ranges and defaults are the native app's (gpui/crates/lattice-settings,
 * model/terminal.rs), and every default is how the terminal worked before it
 * had a page of its own, so a store that never chose one reads as it always did.
 *
 * Also the commands a code file runs with when its writer chose one, which
 * live here and never in the project folder: opening a project must not be
 * able to choose what Run types into a shell.
 */
import { changedFields, sharedSetting, useSharedSetting } from "../settings/shared-setting";
import { normalizeFontName } from "../settings/editor-fonts";

/* eslint-disable lingui/no-unlocalized-strings -- stored words and storage keys */

export const TERMINAL_SCHEMES = ["follow", "vscode", "github", "one", "solarized", "catppuccin", "tokyo-night", "dracula", "nord", "monokai"] as const;
export type TerminalScheme = (typeof TERMINAL_SCHEMES)[number];
export const TERMINAL_MODES = ["app", "dark", "light"] as const;
export type TerminalMode = (typeof TERMINAL_MODES)[number];
export const TERMINAL_CURSORS = ["bar", "block", "underline"] as const;
export type TerminalCursor = (typeof TERMINAL_CURSORS)[number];
export const TERMINAL_STARTS = ["project", "home", "custom"] as const;
export type TerminalStart = (typeof TERMINAL_STARTS)[number];

export const TERMINAL_FONT_SIZE = 12;
export const TERMINAL_FONT_SIZE_RANGE = [10, 24] as const;
export const TERMINAL_LINE_HEIGHT = 1.2;
export const TERMINAL_LINE_HEIGHT_RANGE = [1, 2] as const;
export const TERMINAL_SCROLLBACK = 5000;
export const TERMINAL_SCROLLBACK_RANGE = [100, 100_000] as const;
/** The ratio a program's colour is lifted to when higher contrast is on; 1 asks for none. */
const MINIMUM_CONTRAST = 4.5;

export type TerminalSettings = {
  scheme: TerminalScheme;
  mode: TerminalMode;
  higherContrast: boolean;
  /** A face for the terminal, or "" to follow the source editor's. */
  fontFamily: string;
  fontSize: number;
  lineHeight: number;
  ligatures: boolean;
  cursor: TerminalCursor;
  cursorBlink: boolean;
  /** The shell: "" for the login shell, else a path from the list the host gives (or, with `shellCustom`, any path). */
  shell: string;
  shellCustom: boolean;
  /** The typed shell's arguments, as a command line. */
  shellArgs: string;
  loginShell: boolean;
  startIn: TerminalStart;
  /** The folder of `startIn: "custom"`. */
  startFolder: string;
  scrollback: number;
  copyOnSelect: boolean;
  /** macOS: the Option key sends Escape-prefixed keys, as Meta does. */
  optionAsMeta: boolean;
};

export const DEFAULT_TERMINAL_SETTINGS: TerminalSettings = {
  scheme: "follow",
  mode: "app",
  higherContrast: true,
  fontFamily: "",
  fontSize: TERMINAL_FONT_SIZE,
  lineHeight: TERMINAL_LINE_HEIGHT,
  ligatures: false,
  cursor: "bar",
  cursorBlink: true,
  shell: "",
  shellCustom: false,
  shellArgs: "",
  loginShell: true,
  startIn: "project",
  startFolder: "",
  scrollback: TERMINAL_SCROLLBACK,
  copyOnSelect: false,
  optionAsMeta: false,
};

function choice<T extends string>(value: unknown, allowed: readonly T[], fallback: T): T {
  return typeof value === "string" && (allowed as readonly string[]).includes(value) ? (value as T) : fallback;
}

function flag(value: unknown, fallback: boolean): boolean {
  return typeof value === "boolean" ? value : fallback;
}

function limited(value: unknown, fallback: number, [min, max]: readonly [number, number]): number {
  const number = typeof value === "string" && value.trim() ? Number(value) : value;
  return typeof number === "number" && Number.isFinite(number) ? Math.min(max, Math.max(min, number)) : fallback;
}

// eslint-disable-next-line no-control-regex -- control characters are what this strips
const CONTROL = /[\u0000-\u001f\u007f]/g;

function text(value: unknown, limit: number): string {
  return typeof value === "string" ? value.replace(CONTROL, "").slice(0, limit) : "";
}

/** Reads a stored object field by field, so one that is missing or unusable takes its default while the others keep the writer's. */
export function normalizeTerminalSettings(value: unknown): TerminalSettings {
  const fields = typeof value === "object" && value !== null ? (value as Record<string, unknown>) : {};
  const d = DEFAULT_TERMINAL_SETTINGS;
  return {
    scheme: choice(fields.scheme, TERMINAL_SCHEMES, d.scheme),
    mode: choice(fields.mode, TERMINAL_MODES, d.mode),
    higherContrast: flag(fields.higherContrast, d.higherContrast),
    fontFamily: normalizeFontName(fields.fontFamily),
    fontSize: Math.round(limited(fields.fontSize, d.fontSize, TERMINAL_FONT_SIZE_RANGE)),
    lineHeight: Math.round(limited(fields.lineHeight, d.lineHeight, TERMINAL_LINE_HEIGHT_RANGE) * 20) / 20,
    ligatures: flag(fields.ligatures, d.ligatures),
    cursor: choice(fields.cursor, TERMINAL_CURSORS, d.cursor),
    cursorBlink: flag(fields.cursorBlink, d.cursorBlink),
    shell: text(fields.shell, 1024),
    shellCustom: flag(fields.shellCustom, d.shellCustom),
    shellArgs: text(fields.shellArgs, 1024),
    loginShell: flag(fields.loginShell, d.loginShell),
    startIn: choice(fields.startIn, TERMINAL_STARTS, d.startIn),
    startFolder: text(fields.startFolder, 1024),
    scrollback: Math.round(limited(fields.scrollback, d.scrollback, TERMINAL_SCROLLBACK_RANGE)),
    copyOnSelect: flag(fields.copyOnSelect, d.copyOnSelect),
    optionAsMeta: flag(fields.optionAsMeta, d.optionAsMeta),
  };
}

/** xterm.js's `minimumContrastRatio` for the setting. */
export function minimumContrast(settings: TerminalSettings): number {
  return settings.higherContrast ? MINIMUM_CONTRAST : 1;
}

export const TERMINAL_SETTINGS_KEY = "lattice.terminal-settings.v1";

function load(): TerminalSettings {
  try {
    const stored = localStorage.getItem(TERMINAL_SETTINGS_KEY);
    return normalizeTerminalSettings(stored ? JSON.parse(stored) : null);
  } catch {
    return DEFAULT_TERMINAL_SETTINGS;
  }
}

export const terminalSettingsStore = sharedSetting<TerminalSettings>(TERMINAL_SETTINGS_KEY, load, {
  // Only the fields this window changed, so a stale copy never undoes another window's choice.
  merge: (stored, seen, next) => normalizeTerminalSettings(changedFields(stored, seen, next)),
});

export const useTerminalSettings = () => useSharedSetting(terminalSettingsStore);

/** Where a new terminal's shell starts, as the host's `terminal_open` takes it: only what the writer chose. */
export function terminalStartRequest(settings: TerminalSettings) {
  return {
    shell: settings.shell || undefined,
    shellArgs: settings.shellCustom ? settings.shellArgs : undefined,
    login: settings.loginShell,
    startIn: settings.startIn,
    startFolder: settings.startIn === "custom" ? settings.startFolder : undefined,
  };
}
