import { useCallback, useState, type Dispatch, type SetStateAction } from "react";
import type { AppearanceSettings } from "../settings/app-settings";
import { zoomedInterfaceScale, type InterfaceZoomChange } from "../settings/interface-scale";

/**
 * ⌘+, ⌘− and ⌘0 (the command table binds them) step the stored interface
 * size; each change bumps `revealKey`, which raises the size pill
 * (interface-zoom-hud.tsx).
 */
export function useInterfaceZoom(setAppearance: Dispatch<SetStateAction<AppearanceSettings>>) {
  const [revealKey, setRevealKey] = useState(0);
  const zoom = useCallback((change: InterfaceZoomChange) => {
    setAppearance((current) => ({ ...current, interfaceScale: zoomedInterfaceScale(current.interfaceScale, change) }));
    setRevealKey((key) => key + 1);
  }, [setAppearance]);
  return { zoom, revealKey };
}
