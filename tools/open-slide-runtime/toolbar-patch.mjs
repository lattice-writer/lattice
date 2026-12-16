// The editor's toolbar: a warning after the view tabs when the live context
// connection drops, the mode switcher taught the comment mode, and the
// selection report extended for Lattice. Split out of server.mjs, which stages the runtime.

import { moduleFilePath, requireContract } from "./patch-contract.mjs";

export function transformOpenSlideToolbar(source, id) {
  const modulePath = moduleFilePath(id);
  if (!modulePath.endsWith("/@open-slide/core/src/app/routes/slide.tsx")) return null;
  const presentGroup = '<div className="inline-flex items-stretch md:ml-1">';
  // Upstream no longer draws an agent badge. Lattice adds its own warning at
  // the end of the toolbar's left cluster, after the view tabs.
  const leftClusterEnd = `                </Tabs>
              )}
            </div>
`;
  const locale = "import { format, useLocale } from '@/lib/use-locale';\n";
  const reporterStart = "function SelectionReporter() {";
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
    leftClusterEnd,
    locale,
    reporterStart,
    selectionReporter,
    menuModes,
  ], "toolbar layout");
  let transformed = source.replace(
    presentGroup,
    '<div data-lattice-present className="inline-flex items-stretch md:ml-1">',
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
    leftClusterEnd,
    leftClusterEnd.replace(
      "            </div>\n",
      "              {import.meta.env.DEV && <AgentConnectionWarning />}\n            </div>\n",
    ),
  );
  transformed = transformed.replace(
    locale,
    `${locale}import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from '@/components/ui/tooltip';
import { useAgentSocketConnected } from '@/lib/use-agent-socket';
`,
  );
  const warning = `const AGENT_DISCONNECTED_COPY: Record<string, { label: string; tooltip: string }> = {
  en: {
    label: 'Live context disconnected',
    tooltip: 'The current slide and inspector selection are not syncing. The agent can still edit deck files. Reopen the presentation to restore live context.',
  },
  'zh-CN': {
    label: '页面上下文未同步',
    tooltip: '当前页面与检查器选区未同步。Agent 仍可编辑演示文稿文件；请重新打开演示文稿以恢复实时上下文。',
  },
};

function AgentConnectionWarning() {
  const t = useLocale();
  const connected = useAgentSocketConnected();
  if (connected) return null;
  const copy = AGENT_DISCONNECTED_COPY[t.id] ?? AGENT_DISCONNECTED_COPY.en;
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
              {copy.label}
            </button>
          }
        />
        <TooltipContent
          side="bottom"
          align="start"
          className="w-max max-w-[min(520px,calc(100vw-2rem))] text-center leading-relaxed"
        >
          {copy.tooltip}
        </TooltipContent>
      </Tooltip>
    </TooltipProvider>
  );
}

`;
  transformed = transformed.replace(reporterStart, `${warning}${reporterStart}`);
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
