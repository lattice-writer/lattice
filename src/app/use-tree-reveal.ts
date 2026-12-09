import { useCallback, useState } from "react";
import type { TrellisController } from "../trellis/trellis-controller";

/** Project paths for the tree to select and scroll into view, as an import or an Agent folder link names them. */
export function useTreeReveal(trellis: Pick<TrellisController, "showPanel">) {
  const [revealRequest, setRevealRequest] = useState<{ paths: string[]; serial: number } | null>(null);
  const revealInTree = useCallback((paths: string[]) => {
    // The tree may be behind another tab; showing it keeps the writer's focus where it was.
    trellis.showPanel("project", { focus: false });
    setRevealRequest((previous) => ({ paths, serial: (previous?.serial ?? 0) + 1 }));
  }, [trellis]);
  return { revealRequest, revealInTree };
}
