import { describe, expect, it } from "vitest";
import { CODE_THEMES, codeThemeProperties, resolveCodeThemeKind } from "./code-themes";
import { compositeHex, contrastRatio } from "./theme-customization";

// Issue #2204: a source selection is seen at a glance, drawn as the PDF draws
// its own (#3d7af2 at 35%), with every colour of the text still at 3:1 or
// better over it.
describe("a code theme's source selection", () => {
  const grounds = { light: "#fafafa", dark: "#1f1f22" } as const;
  for (const theme of CODE_THEMES.filter((id) => id !== "lattice")) {
    for (const app of ["light", "dark"] as const) {
      it(`${theme} in a ${app} app is the PDF's blue`, () => {
        const kind = resolveCodeThemeKind(theme, "auto", app);
        const properties = codeThemeProperties(theme, kind, app);
        const share = Number(properties["--code-source-selection-focused"]!.match(/#3d7af2 ([\d.]+)%/)![1]) / 100;
        const ground = kind === app ? grounds[app] : properties["--code-ground"]!;
        const inks = Object.entries(properties).filter(([name]) => name === "--code-ink" || name.startsWith("--syntax-"));
        const selected = compositeHex("#3d7af2", share, ground);
        expect(share).toBe(0.35);
        expect(Math.min(...inks.map(([, ink]) => contrastRatio(ink, selected)))).toBeGreaterThanOrEqual(3);
      });
    }
  }
});
