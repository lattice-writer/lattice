import { describe, expect, it } from "vitest";
import { DEFAULT_TERMINAL_SETTINGS, minimumContrast, normalizeTerminalSettings, terminalStartRequest } from "./terminal-settings";

// Intent: the classic terminal settings take the native app's fields and defaults (LATT-140).
describe("terminal settings", () => {
  it("starts from the native defaults", () => {
    expect(normalizeTerminalSettings(null)).toEqual({
      scheme: "follow", mode: "app", higherContrast: true,
      fontFamily: "", fontSize: 12, lineHeight: 1.2, ligatures: false,
      cursor: "bar", cursorBlink: true,
      shell: "", shellCustom: false, shellArgs: "", loginShell: true,
      startIn: "project", startFolder: "",
      scrollback: 5000, copyOnSelect: false, optionAsMeta: false,
    });
  });

  it("keeps a usable field when its neighbour is unusable, and clamps numbers into their range", () => {
    const settings = normalizeTerminalSettings({ scheme: "nord", cursor: "wide", fontSize: 99, lineHeight: 1.234, scrollback: 5, copyOnSelect: "yes" });
    expect(settings).toMatchObject({ scheme: "nord", cursor: "bar", fontSize: 24, lineHeight: 1.25, scrollback: 100, copyOnSelect: false });
  });

  it("drops control characters from text fields", () => {
    expect(normalizeTerminalSettings({ shell: "/bin/zsh\n-c evil" }).shell).toBe("/bin/zsh-c evil");
  });

  it("raises contrast only when asked", () => {
    expect(minimumContrast(DEFAULT_TERMINAL_SETTINGS)).toBeGreaterThan(1);
    expect(minimumContrast({ ...DEFAULT_TERMINAL_SETTINGS, higherContrast: false })).toBe(1);
  });

  it("sends the host only what the writer chose", () => {
    expect(terminalStartRequest(DEFAULT_TERMINAL_SETTINGS)).toEqual({ shell: undefined, shellArgs: undefined, login: true, startIn: "project", startFolder: undefined });
    expect(terminalStartRequest({ ...DEFAULT_TERMINAL_SETTINGS, shell: "/bin/fish", shellCustom: true, shellArgs: "-i", startIn: "custom", startFolder: "~/w" }))
      .toEqual({ shell: "/bin/fish", shellArgs: "-i", login: true, startIn: "custom", startFolder: "~/w" });
  });
});
