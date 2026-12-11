import { useTrellisUi, type TrellisController } from "./trellis-controller";

/**
 * Only the workspace fields App reads: the rest of the state (ready, other
 * panels' presence, hidden panels…) changes during the layout restore and
 * must not re-render App. One subscription, not one per field, because each
 * is two hooks on every App render; the snapshot is a string so an
 * unchanged answer does not re-render.
 */
export function useAppTrellisFlags(trellis: TrellisController) {
  const flags = useTrellisUi(trellis, (ui) => (
    [ui.present.agent, ui.visible.agent, ui.pdfLive, ui.editorHibernated, ui.dirty, ui.focus, ui.focusPdf].map((flag) => (flag ? "1" : "0")).join("")
  ));
  const [agentPresent, agentVisible, pdfLive, editorHibernated, workspaceDirty, focusMode, focusPdf] = [...flags].map((flag) => flag === "1");
  return { agentPresent, agentVisible, pdfLive, editorHibernated, workspaceDirty, focusMode, focusPdf };
}
