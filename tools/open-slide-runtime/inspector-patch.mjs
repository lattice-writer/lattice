// Lattice's changes to Open Slide's inspector: its badge, whether it starts
// open, how it keeps a selection across hot reloads, and when it redraws the
// selection box.

import { moduleFilePath, replaceRequired, requireContract } from "./patch-contract.mjs";

export function transformOpenSlideInspectorPanel(source, id) {
  const modulePath = moduleFilePath(id);
  if (!modulePath.endsWith("/@open-slide/core/src/app/components/inspector/inspector-panel.tsx")) return null;
  const agentImport = "import { useAgentSocketConnected } from '@/lib/use-agent-socket';\n";
  const badgeCall = "          <AgentWatchingBadge />\n";
  const badgeStart = "function AgentWatchingBadge() {";
  const badgeEnd = "function readSnapshot(el: HTMLElement): ElementSnapshot {";
  requireContract(source, [
    agentImport,
    badgeCall,
    badgeStart,
    badgeEnd,
  ], "inspector agent badge");
  // Lattice shows included context beside the agent composer. A second badge
  // inside the inspector claims the agent is actively watching and duplicates
  // connection state without giving the user another action.
  let transformed = source
    .replace(agentImport, "")
    .replace(badgeCall, "");
  const start = transformed.indexOf(badgeStart);
  const end = transformed.indexOf(badgeEnd, start);
  transformed = `${transformed.slice(0, start)}${transformed.slice(end)}`;
  return transformed;
}

export function transformOpenSlideInspectorDefault(source, id) {
  const modulePath = moduleFilePath(id);
  if (!modulePath.endsWith("/@open-slide/core/src/app/components/inspector/inspector-provider.tsx")) return null;
  const widthDefault = `  const [panelOpen, setPanelOpen] = useState(
    () => typeof window !== 'undefined' && window.innerWidth >= 1024,
  );`;
  requireContract(source, [widthDefault], "inspector panel default");
  // Since 2.0.0-beta.5 the format sidebar opens whenever the frame is at least
  // 1024 px wide, which in Lattice's editor pane means nearly every deck opens
  // with it covering the canvas. Start closed; the Format toggle still opens it.
  return source.replace(widthDefault, "  const [panelOpen, setPanelOpen] = useState(false);");
}

export function transformOpenSlideSelection(source, id) {
  const modulePath = moduleFilePath(id);
  if (!modulePath.endsWith("/@open-slide/core/src/app/components/inspector/inspector-provider.tsx")) return null;
  const reattach = `        const anchor = target.anchor.isConnected
          ? target.anchor
          : (findRememberedTarget(root, target.canvasPath) ??
            root.querySelector<HTMLElement>(\`[data-slide-loc="\${target.line}:\${target.column}"]\`));
        if (!anchor) return target;`;
  const selectionEnd = `      });
      if (changed) setSelection(next);`;
  requireContract(source, [reattach, selectionEnd], "selection recovery");
  // A comment causes HMR to replace DOM instances. Shared components have the
  // same source location, and canvas paths can point at a sibling after a
  // reorder. Recover only an unchanged, unique instance; preserve connected
  // targets and drop ambiguous detached targets from beta.5's multi-selection.
  return source.replace(reattach, `        let anchor: HTMLElement | null = target.anchor;
        if (!anchor.isConnected) {
          const matches = Array.from(root.querySelectorAll<HTMLElement>(
            \`[data-slide-loc="\${target.line}:\${target.column}"]\`,
          )).filter((element) =>
            element.tagName === target.anchor.tagName
            && element.textContent === target.anchor.textContent
          );
          anchor = matches.length === 1 ? matches[0] : null;
          if (!anchor) {
            changed = true;
            return null;
          }
        }`).replace(selectionEnd, `      }).filter((target): target is SelectedTarget => target !== null);
      if (changed) setSelection(next);`);
}

export function transformOpenSlideSelectionBox(source, id) {
  const modulePath = moduleFilePath(id);
  if (!modulePath.endsWith("/@open-slide/core/src/app/components/inspector/inspect-overlay.tsx")) return null;
  // A side panel that narrows the pane resizes the overlay before SlideCanvas
  // has refitted the slide, and a new CSS scale resizes neither the overlay
  // nor the selected element, so the box kept the old place. The canvas's
  // frame is what takes the new size.
  return replaceRequired(source, "    if (overlayRef.current) observer.observe(overlayRef.current);\n", `    if (overlayRef.current) observer.observe(overlayRef.current);
    const frame = readCanvas()?.root.parentElement;
    if (frame) observer.observe(frame);
`, "selection box tracking");
}
