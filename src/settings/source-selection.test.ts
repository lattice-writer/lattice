import { describe, expect, it } from "vitest";
import { CODE_THEMES, codeThemeProperties, resolveCodeThemeKind } from "./code-themes";
import { compositeHex, contrastRatio } from "./theme-customization";

// The ask: the source editor's selection is the other surfaces' blue, and every
// syntax colour still reads at 4.5:1 over it; where 35% cannot, the deepest
// share that can.
describe("a code theme's source selection", () => {
  const grounds = { light: "#fafafa", dark: "#1f1f22" } as const;
  for (const theme of CODE_THEMES.filter((id) => id !== "lattice")) {
    for (const app of ["light", "dark"] as const) {
      it(`${theme} in a ${app} app is the deepest blue its text reads over`, () => {
        const kind = resolveCodeThemeKind(theme, "auto", app);
        const properties = codeThemeProperties(theme, kind, app);
        const share = Number(properties["--code-source-selection-focused"]!.match(/#3d7af2 ([\d.]+)%/)![1]) / 100;
        const ground = kind === app ? grounds[app] : properties["--code-ground"]!;
        const inks = Object.entries(properties).filter(([name]) => name === "--code-ink" || name.startsWith("--syntax-"));
        const lowest = (alpha: number) => Math.min(...inks.map(([, ink]) => contrastRatio(ink, compositeHex("#3d7af2", alpha, ground))));
        expect(share).toBeGreaterThan(0.04);
        expect(share).toBeLessThanOrEqual(0.35);
        expect(lowest(share)).toBeGreaterThanOrEqual(4.5);
        // On the window every tint's ground is held to the same bar, so only a
        // theme on its own ground has no room left on this one.
        if (kind !== app && share < 0.35) expect(lowest(share + 0.01)).toBeLessThan(4.5);
      });
    }
  }
});
