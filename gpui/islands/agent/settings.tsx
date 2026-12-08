/**
 * The Agent island's `settings` surface: Settings › Providers, MCP, Skills
 * and Usage & limits, Synara's own settings pages for the open project, as
 * the Tauri app's Settings dialog hosts them (`src/settings/settings-dialog.tsx`,
 * `synara-settings-pane.tsx`). One frame serves the four, so switching
 * between them is a message to the loaded page, never a reload.
 * The page is the dialog's content column: its scroll area here is the one
 * the Tauri dialog's page scrolls in, and the pane sizes the frame and
 * forwards its wheel to it exactly as it does there.
 *
 * Host to page, for `settings` (beside `main.tsx`'s protocol):
 *   agent:settings-layout { compact, section, label }  Settings' compact insets and the Synara page
 *                                            on screen (providers, integrations, skills, usage)
 *   agent:settings-target { target }         a place on Settings › Providers to reveal
 */
import { useEffect, useRef, useState } from "react";
import { useLingui } from "@lingui/react/macro";
import { ScrollArea } from "../../../src/components/ui/scroll-area";
import { SynaraSettingsPane } from "../../../src/settings/synara-settings-pane";
import { useSynaraRuntime } from "../../../src/agent/use-synara-runtime";
import { synaraFrameUrl } from "../../../src/agent/synara-runtime";
import { host } from "../shared/host";
import type { ThemeAccent, ThemeTint, Translucency } from "../../../src/settings/theme-customization";

export type SettingsLayout = {
  /** Settings' compact insets (the GPUI dialog in its narrow form). */
  compact: boolean;
  /** Synara's settings section on screen (`SYNARA_SETTINGS_SECTIONS`'s values). */
  section: string;
  /** The Settings tab's own label, in the interface language; null for Providers'. */
  label: string | null;
  /** A place on the page to open and reveal; a fresh object per request. */
  target: { target: string } | null;
};

/**
 * Settings' layout as the host sends it. Called by the page's root, so it
 * listens from the page's first message on, whichever surface opens.
 */
export function useSettingsLayout(): SettingsLayout {
  const [settings, setSettings] = useState<SettingsLayout>({ compact: false, section: "providers", label: null, target: null });
  useEffect(() => {
    const bridge = host();
    const stops = [
      bridge.on("agent:settings-layout", (payload) => {
        const layout = (payload ?? {}) as { compact?: unknown; section?: unknown; label?: unknown };
        setSettings((current) => ({
          ...current,
          compact: Boolean(layout.compact),
          section: typeof layout.section === "string" ? layout.section : current.section,
          label: typeof layout.label === "string" ? layout.label : current.label,
        }));
      }),
      bridge.on("agent:settings-target", (payload) => {
        const target = (payload as { target?: unknown } | null)?.target;
        if (typeof target === "string") setSettings((current) => ({ ...current, target: { target } }));
      }),
    ];
    return () => { for (const stop of stops) stop(); };
  }, []);
  return settings;
}

export function SettingsSurface(props: {
  projectRoot: string;
  locale: "en" | "zh-CN";
  theme: "light" | "dark";
  tint: ThemeTint;
  appearance: { translucency: Translucency; translucent: boolean; accent: ThemeAccent };
  layout: SettingsLayout;
}) {
  const { t } = useLingui();
  const { runtime, retry } = useSynaraRuntime(true);
  const viewportRef = useRef<HTMLDivElement>(null);
  const url = runtime.state === "ready" && runtime.origin
    ? synaraFrameUrl({
      origin: runtime.origin,
      path: "/settings",
      workspaceRoot: props.projectRoot,
      theme: props.theme,
      locale: props.locale,
      surface: "drawer",
      hostOrigin: window.location.origin,
      authToken: runtime.authToken,
    })
    : null;
  return (
    <ScrollArea className="settings-content agent-island-host" viewportRef={viewportRef} fadeEdges={false}>
      <SynaraSettingsPane
        runtime={runtime}
        section={props.layout.section}
        url={url}
        synaraSettingsLabel={props.layout.label ?? t`Providers`}
        viewportRef={viewportRef}
        appearance={{ theme: props.theme, tint: props.tint, ...props.appearance }}
        target={props.layout.target}
        compact={props.layout.compact}
        onRetry={retry}
      />
    </ScrollArea>
  );
}
