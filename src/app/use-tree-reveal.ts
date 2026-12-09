import { useCallback, useReducer } from "react";
import type { TrellisController } from "../trellis/trellis-controller";

/** `serial` counts up on every request, so asking again for the same paths still reaches the tree. */
type RevealRequest = { paths: string[]; serial: number };

function nextRevealRequest(previous: RevealRequest | null, paths: string[]): RevealRequest | null {
  return { paths, serial: (previous?.serial ?? 0) + 1 };
}

/** Project paths for the tree to select and scroll into view, as an import or an Agent folder link names them. */
export function useTreeReveal(trellis: Pick<TrellisController, "showPanel">) {
  const [revealRequest, requestReveal] = useReducer(nextRevealRequest, null);
  const revealInTree = useCallback((paths: string[]) => {
    // The tree may be behind another tab; showing it keeps the writer's focus where it was.
    trellis.showPanel("project", { focus: false });
    requestReveal(paths);
  }, [trellis]);
  return { revealRequest, revealInTree };
}
