// The editor's toolbar: Lattice's own badges in place of upstream's agent
// badge, the mode switcher taught the comment mode, and connection trouble
// reported as a warning. Split out of server.mjs, which stages the runtime.

import { moduleFilePath, requireContract } from "./patch-contract.mjs";

export function transformOpenSlideToolbar(source, id) {
  const modulePath = moduleFilePath(id);
  if (!modulePath.endsWith("/@open-slide/core/src/app/routes/slide.tsx")) return null;
  const presentGroup = '<div className="inline-flex items-stretch">';
  const badgeCall = "{import.meta.env.DEV && <AgentConnectedBadge />}";
  const badgeStart = "function AgentConnectedBadge() {";
  const badgeEnd = "function SelectionReporter() {";
  const selectionReporter = `function SelectionReporter() {
  const { selected } = useInspector();
  useEffect(() => {
    if (!import.meta.hot) return;
    const selection = selected
      ? {
          line: selected.line,
          column: selected.column,
          tagName: selected.anchor.tagName.toLowerCase(),
          text: (selected.anchor.textContent ?? '').replace(/\\s+/g, ' ').trim().slice(0, 120),
        }
      : null;
    import.meta.hot.send('open-slide:current', { selection });
  }, [selected]);
  return null;
}`;
  const menuModes = `  const { active, toggle, panelOpen, panelHidden, togglePanel } = useInspector();
  return (
    <>
      <DropdownMenuGroup>
        <DropdownMenuRadioGroup
          value={active ? 'edit' : 'preview'}
          onValueChange={(value) => {
            if ((value === 'edit') !== active) toggle();
          }}
        >
          <DropdownMenuRadioItem value="preview">{t.inspector.previewMode}</DropdownMenuRadioItem>
          <DropdownMenuRadioItem value="edit">{t.inspector.editMode}</DropdownMenuRadioItem>
        </DropdownMenuRadioGroup>`;
  requireContract(source, [
    presentGroup,
    badgeCall,
    badgeStart,
    badgeEnd,
    selectionReporter,
    menuModes,
  ], "toolbar layout");
  let transformed = source.replace(
    presentGroup,
    '<div data-lattice-present className="inline-flex items-stretch">',
  );
  // Below 640 px the mode switcher moves into the More menu, which upstream
  // never taught the comment mode: the menu shows Preview while commenting and
  // cannot leave it. Lattice's editor pane is often that narrow, so offer all
  // three modes there.
  transformed = transformed.replace(menuModes, `  const { mode, setMode, active, panelOpen, panelHidden, togglePanel } = useInspector();
  return (
    <>
      <DropdownMenuGroup>
        <DropdownMenuRadioGroup
          value={mode}
          onValueChange={(value) => setMode(value as typeof mode)}
        >
          <DropdownMenuRadioItem value="preview">{t.inspector.previewMode}</DropdownMenuRadioItem>
          <DropdownMenuRadioItem value="edit">{t.inspector.editMode}</DropdownMenuRadioItem>
          <DropdownMenuRadioItem value="comment">{t.inspector.commentMode}</DropdownMenuRadioItem>
        </DropdownMenuRadioGroup>`);
  transformed = transformed.replace(
    badgeCall,
    "{import.meta.env.DEV && <AgentConnectionWarning />}",
  );
  const start = transformed.indexOf(badgeStart);
  const end = transformed.indexOf(badgeEnd, start);
  const warning = `function AgentConnectionWarning() {
  const t = useLocale();
  const connected = useAgentSocketConnected();
  if (connected) return null;
  return (
    <TooltipProvider delay={200}>
      <Tooltip>
        <TooltipTrigger
          render={
            <button
              type="button"
              className="ml-1 flex shrink-0 cursor-help items-center gap-1.5 rounded-[3px] border border-hairline bg-card px-1.5 py-0.5 text-[10.5px] text-foreground/85 outline-none transition-colors duration-150 hover:bg-muted/50 focus-visible:ring-2 focus-visible:ring-ring/30"
            >
              <span aria-hidden className="relative inline-flex size-1.5 rounded-full bg-rose-500" />
              {t.slide.agentDisconnected}
            </button>
          }
        />
        <TooltipContent
          side="bottom"
          align="start"
          className="w-max max-w-[min(520px,calc(100vw-2rem))] text-center leading-relaxed"
        >
          {t.slide.agentDisconnectedTooltip}
        </TooltipContent>
      </Tooltip>
    </TooltipProvider>
  );
}

`;
  transformed = `${transformed.slice(0, start)}${warning}${transformed.slice(end)}`;
  return transformed.replace(
    selectionReporter,
    selectionReporter
      .replace(".slice(0, 120)", ".slice(0, 12_000)")
      .replace(
        "const { selected } = useInspector();",
        "const { slideId, selected, pendingCount, comments } = useInspector();",
      )
      .replace(
        "{ selection });",
        "{ slideId, selection, pendingEdits: pendingCount > 0, pendingComments: comments });",
      )
      .replace("}, [selected]);", "}, [comments, pendingCount, selected, slideId]);"),
  );
}
