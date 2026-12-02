import { beforeEach, describe, expect, it, vi } from "vitest";

const loads: { locale: string; finish: () => void }[] = [];
let active = "";
let generation = 0;

vi.mock("../../../src/i18n", () => ({
  i18n: { get locale() { return active; } },
  activateAppLocale: (locale: string) => {
    const mine = ++generation;
    return new Promise<void>((resolve) => {
      loads.push({
        locale,
        finish: () => {
          if (mine === generation) active = locale;
          resolve();
        },
      });
    });
  },
}));

describe("activateLocale", () => {
  beforeEach(() => {
    vi.resetModules();
    loads.length = 0;
    active = "";
    generation = 0;
  });

  it("switches back to the language still active while another one loads", async () => {
    const { activateLocale } = await import("./locale");
    const boot = activateLocale("en");
    loads[0].finish();
    await boot;
    // The host's stale Chinese open, then its English, before Chinese lands.
    const chinese = activateLocale("zh-CN");
    const english = activateLocale("en");
    loads[1].finish();
    loads[2]?.finish();
    await Promise.all([chinese, english]);
    expect(loads.map((load) => load.locale)).toEqual(["en", "zh-CN", "en"]);
    expect(active).toBe("en");
  });

  it("loads a language once while it stays the one asked for", async () => {
    const { activateLocale } = await import("./locale");
    const first = activateLocale("zh-CN");
    expect(activateLocale("zh-CN")).toBe(first);
    loads[0].finish();
    await first;
    expect(loads).toHaveLength(1);
    expect(active).toBe("zh-CN");
  });
});
