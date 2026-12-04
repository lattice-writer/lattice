/**
 * The theme the Agent's page paints with: the root element's attributes,
 * which the bridge keeps as the host's (`host:theme`).
 */
import { useEffect, useState } from "react";
import { host } from "../shared/host";
import type { ThemeTint } from "../../../src/settings/theme-customization";

function rootTheme() {
  const dataset = document.documentElement.dataset;
  return {
    theme: dataset.theme === "dark" ? "dark" as const : "light" as const,
    tint: (dataset.tint ?? "graphite") as ThemeTint,
  };
}

export function useRootTheme() {
  const [theme, setTheme] = useState(rootTheme);
  useEffect(() => host().on("host:theme", () => setTheme(rootTheme())), []);
  return theme;
}
