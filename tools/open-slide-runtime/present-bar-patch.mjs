// The presenter bar's per-button visibility, and the Customize entry that
// turns it into something the writer can use from the bar itself.
//
// Upstream draws each control straight into one flex row, so every button is
// always there and a writer who never enters a window can do nothing about the
// fullscreen glyph. The bar is rebuilt here as a table of entries grouped where
// upstream drew dividers: hiding an entry removes it and, when it was a group's
// last entry, the divider in front of that group, so the remaining controls stay
// centred with no gap. The preference itself lives in present-bar.mjs.
//
// Every edit is contract-checked (patch-contract.mjs), so an @open-slide/core
// upgrade that moves this markup fails the build instead of shipping a
// half-patched bar.

import { requireContract } from "./patch-contract.mjs";

const CONTROL_BAR = "/@open-slide/core/src/app/components/present/control-bar.tsx";

/** The controls the wide bar draws, the entrance to the checklist excluded. */
const BAR_CONTROL_COUNT = 10;
const LOCALE_ROOT = "/@open-slide/core/src/locale/";

/** The locales whose catalogs get the bar's new copy, and that copy. */
const LOCALE_STRINGS = {
  en: {
    customizeAria: "Customize the toolbar",
    customizeTitle: "Toolbar buttons",
    showAll: "Show all",
    customizeHint:
      "Esc closes this list; press it again to leave the presentation. Any button you hide can be shown again here.",
  },
  es: {
    customizeAria: "Personalizar la barra",
    customizeTitle: "Botones de la barra",
    showAll: "Mostrar todo",
    customizeHint:
      "Esc cierra esta lista; vuelve a pulsarlo para salir de la presentación. Aquí puedes volver a mostrar cualquier botón oculto.",
  },
  ja: {
    customizeAria: "ツールバーをカスタマイズ",
    customizeTitle: "ツールバーのボタン",
    showAll: "すべて表示",
    customizeHint: "Esc キーでこのリストを閉じ、もう一度押すとプレゼンを終了します。隠したボタンはここで再び表示できます。",
  },
  "zh-cn": {
    customizeAria: "自定义工具栏",
    customizeTitle: "工具栏按钮",
    showAll: "全部显示",
    customizeHint: "按 Esc 关闭此列表，再按一次退出演示。隐藏的按钮都可以在这里重新显示。",
  },
  "zh-tw": {
    customizeAria: "自訂工具列",
    customizeTitle: "工具列按鈕",
    showAll: "全部顯示",
    customizeHint: "按 Esc 關閉此列表，再按一次離開簡報。隱藏的按鈕都可以在這裡重新顯示。",
  },
};

const LOCALE_KEYS = ["customizeAria", "customizeTitle", "showAll", "customizeHint"];

export function transformOpenSlidePresentBar(source, id) {
  const modulePath = id.split("?", 1)[0].replaceAll("\\", "/");
  if (modulePath.endsWith(CONTROL_BAR)) return patchControlBar(source);
  if (!modulePath.includes(LOCALE_ROOT)) return null;
  const file = modulePath.slice(modulePath.indexOf(LOCALE_ROOT) + LOCALE_ROOT.length);
  if (file === "types.ts") {
    const anchor = "    exitAria: string;\n";
    requireContract(source, [anchor], "presenter bar locale types");
    return source.replace(anchor, `${anchor}${LOCALE_KEYS.map((key) => `    ${key}: string;\n`).join("")}`);
  }
  const strings = LOCALE_STRINGS[file.replace(/\.ts$/, "")];
  if (!strings) return null;
  const anchor = /^ {4}exitAria: '.*',$/m.exec(source);
  if (!anchor) throw new Error("Open Slide's presenter bar locale copy changed");
  const added = LOCALE_KEYS.map((key) => `    ${key}: '${strings[key]}',`).join("\n");
  return source.replace(anchor[0], `${anchor[0]}\n${added}`);
}

function patchControlBar(source) {
  const typeImport = "import { createContext, useContext, useEffect, useState } from 'react';";
  requireContract(source, [typeImport, "  ChevronLeft,\n", "  Square,\n"], "presenter bar imports");
  let transformed = source
    .replace(
      typeImport,
      "import { Fragment, createContext, useCallback, useContext, useEffect, useRef, useState } from 'react';",
    )
    .replace("  ChevronLeft,\n", "  Check,\n  ChevronLeft,\n")
    .replace("  Square,\n", "  Settings2,\n  Square,\n");

  // The hoisted state, the grouped entries, and the two class lists that keep
  // the bar (and its checklist) hittable while the writer is using it.
  const personaAnchor = `  const fullscreenAria = windowed ? t.present.enterFullscreenAria : t.present.exitFullscreenAria;`;
  transformed = replaceRequiredIn(
    transformed,
    personaAnchor,
    `${personaAnchor}
  const bar = usePresentBarVisibility();
  const [customizeOpen, setCustomizeOpen] = useState(false);
  // The bar hides itself while the pointer is away; a checklist clicked open
  // must outlive that, or the writer's next move dismisses what they opened.
  const barShown = visible || customizeOpen;
  // One name per bar button, in bar order: the tooltips use these, and so does
  // the checklist, so a hidden button is always named the way it was drawn.
  const barLabels: Record<string, string> = {
    prev: t.present.prevSlideAria,
    next: t.present.nextSlideAria,
    overview: t.present.overviewAria,
    blackout: t.present.blackoutAria,
    whiteout: t.present.whiteoutAria,
    laser: t.present.laserAria,
    presenter: t.present.presenterAria,
    fullscreen: fullscreenAria,
    help: t.present.helpAria,
    exit: t.present.exitAria,
  };`,
    "presenter bar state",
  );

  const entriesAnchor = `  const handleMobileAction = (action: () => void) => {
    action();
    onMobileInteraction();
  };`;
  transformed = replaceRequiredIn(
    transformed,
    entriesAnchor,
    `${entriesAnchor}

  // One component for both bars: the checklist is the way back, so it has to
  // exist wherever a button can be hidden.
  const checklist = customizeOpen ? (
    <PresentBarChecklist
      names={Object.entries(barLabels)
        .filter(([entryId]) => entryId !== 'exit' || allowExit)
        .map(([entryId, label]) => ({ id: entryId, name: barButtonName(label) }))}
      hidden={bar.hidden}
      onToggle={(entryId) =>
        bar.save(
          bar.hidden.includes(entryId)
            ? bar.hidden.filter((hiddenId) => hiddenId !== entryId)
            : [...bar.hidden, entryId],
        )
      }
      onShowAll={() => bar.save([])}
      onClose={() => setCustomizeOpen(false)}
    />
  ) : null;

  // Where upstream drew dividers, and which control each slot holds. Filtering
  // here rather than inside each control is what keeps the bar tidy: a group
  // whose entries are all hidden draws no divider either, and the bar stays
  // centred on what remains.
  const barGroups: BarGroup[] = [
    {
      key: 'navigate',
      entries: [
        {
          id: 'prev',
          node: (
            <BarButton label={barLabels.prev} onClick={onPrev} disabled={index === 0}>
              <ChevronLeft className="size-4" />
            </BarButton>
          ),
        },
        {
          id: 'next',
          node: (
            <BarButton label={barLabels.next} onClick={onNext} disabled={index >= total - 1}>
              <ChevronRight className="size-4" />
            </BarButton>
          ),
        },
      ],
    },
    {
      key: 'counter',
      entries: [
        {
          id: 'counter',
          node: (
            <span className="px-2 font-mono text-[11.5px] tracking-[0.08em] tabular-nums uppercase select-none text-white/85">
              <span className="text-white">{pad2(index + 1)}</span>
              <span className="text-white/35"> / </span>
              <span>{pad2(total)}</span>
            </span>
          ),
        },
      ],
    },
    { key: 'clock', entries: [{ id: 'clock', node: <ElapsedClock startedAt={startedAt} /> }] },
    {
      key: 'tools',
      entries: [
        {
          id: 'overview',
          node: (
            <BarButton label={barLabels.overview} onClick={onOverview}>
              <Grid2x2 className="size-4" />
            </BarButton>
          ),
        },
        {
          id: 'blackout',
          node: (
            <BarButton
              label={barLabels.blackout}
              onClick={() => onBlackout('black')}
              active={blackout === 'black'}
            >
              <Square className="size-4 fill-current" />
            </BarButton>
          ),
        },
        {
          id: 'whiteout',
          node: (
            <BarButton
              label={barLabels.whiteout}
              onClick={() => onBlackout('white')}
              active={blackout === 'white'}
            >
              <Sun className="size-4" />
            </BarButton>
          ),
        },
        {
          id: 'laser',
          node: (
            <BarButton label={barLabels.laser} onClick={onLaser} active={laser}>
              <Crosshair className="size-4" />
            </BarButton>
          ),
        },
        {
          id: 'presenter',
          node: (
            <BarButton label={barLabels.presenter} onClick={onPresenter}>
              <MonitorSpeaker className="size-4" />
            </BarButton>
          ),
        },
        {
          id: 'fullscreen',
          node: (
            <BarButton label={fullscreenAria} onClick={onToggleFullscreen}>
              {windowed ? <Maximize className="size-4" /> : <Minimize className="size-4" />}
            </BarButton>
          ),
        },
        {
          id: 'help',
          node: (
            <BarButton label={barLabels.help} onClick={onHelp}>
              <Keyboard className="size-4" />
            </BarButton>
          ),
        },
      ],
    },
  ];
  if (allowExit) {
    barGroups.push({
      key: 'exit',
      entries: [
        {
          id: 'exit',
          node: (
            <BarButton label={barLabels.exit} onClick={onExit}>
              <LogOut className="size-4" />
            </BarButton>
          ),
        },
      ],
    });
  }
  const shownGroups = barGroups
    .map((group) => ({
      ...group,
      entries: group.entries.filter((entry) => bar.shows(entry.id)),
    }))
    .filter((group) => group.entries.length > 0);`,
    "presenter bar entries",
  );

  // The desktop row: the groups, then the entry that opens the checklist. The
  // entry itself can never be hidden, because it is also the way back.
  const buttonsStart = /^ {12}<BarButton label=\{t\.present\.prevSlideAria\} onClick=\{onPrev\} disabled=\{index === 0\}>$/m.exec(
    transformed,
  );
  if (!buttonsStart) throw new Error("Open Slide's presenter bar buttons changed");
  const mobileBarStart = transformed.indexOf(
    "          <div\n            className={cn(\n              'flex w-fit max-w-[calc(100vw-1.5rem)] md:hidden',",
    buttonsStart.index,
  );
  if (mobileBarStart < 0) throw new Error("Open Slide's presenter bar mobile layout changed");
  // The row between these two anchors is replaced whole, so anything upstream
  // adds to it would vanish silently. Require the parts we know, and the count
  // we re-draw: an extra control fails the build instead of disappearing.
  const replacedRow = transformed.slice(buttonsStart.index, mobileBarStart);
  requireContract(
    replacedRow,
    ["            {allowExit && (", "<BarButton label={t.present.helpAria}"],
    "presenter bar buttons",
  );
  const drawnControls = replacedRow.match(/<BarButton\b/g)?.length ?? 0;
  if (drawnControls !== BAR_CONTROL_COUNT) {
    throw new Error(`Open Slide's presenter bar draws ${drawnControls} controls, not ${BAR_CONTROL_COUNT}`);
  }
  transformed = `${transformed.slice(0, buttonsStart.index)}            {shownGroups.map((group, groupIndex) => (
              <Fragment key={group.key}>
                {groupIndex > 0 && <Divider />}
                {group.entries.map((entry) => (
                  <Fragment key={entry.id}>{entry.node}</Fragment>
                ))}
              </Fragment>
            ))}

            <Divider />

            <div className="relative flex">
              <BarButton
                label={t.present.customizeAria}
                onClick={() => setCustomizeOpen((open) => !open)}
                active={customizeOpen}
              >
                <Settings2 className="size-4" />
              </BarButton>
              {checklist}
            </div>
          </div>

${transformed.slice(mobileBarStart)}`;

  transformed = replaceRequiredIn(
    transformed,
    `        visible
          ? 'translate-y-0 scale-100 opacity-100 blur-none motion-safe:duration-[360ms]'`,
    `        barShown
          ? 'translate-y-0 scale-100 opacity-100 blur-none motion-safe:duration-[360ms]'`,
    "presenter bar reveal",
  );
  transformed = replaceRequiredIn(
    transformed,
    `          <div
            className={cn(
              'hidden h-11 items-center gap-1 rounded-full border border-white/10 bg-black/55 px-2 text-white/85 shadow-[0_8px_30px_-8px_oklch(0_0_0/0.6)] backdrop-blur-md md:flex',
              visible ? 'pointer-events-auto' : 'pointer-events-none',`,
    `          <div
            data-lattice-present-bar=""
            className={cn(
              'hidden h-11 items-center gap-1 rounded-full border border-white/10 bg-black/55 px-2 text-white/85 shadow-[0_8px_30px_-8px_oklch(0_0_0/0.6)] backdrop-blur-md md:flex',
              barShown ? 'pointer-events-auto' : 'pointer-events-none',`,
    "presenter bar hit testing",
  );

  // The narrow bar (below md) draws its own smaller set; the same preference
  // hides those too, so a button the writer removed never reappears in a
  // narrow window.
  for (const [id, mobileButton] of [
    [
      'prev',
      `              <MobileBarButton
                label={t.present.prevSlideAria}
                onClick={() => handleMobileAction(onPrev)}
                disabled={index === 0}
              >
                <ChevronLeft className="size-4" />
              </MobileBarButton>`,
    ],
    [
      'next',
      `              <MobileBarButton
                label={t.present.nextSlideAria}
                onClick={() => handleMobileAction(onNext)}
                disabled={index >= total - 1}
              >
                <ChevronRight className="size-4" />
              </MobileBarButton>`,
    ],
    [
      'overview',
      `              <MobileBarButton
                label={t.present.overviewAria}
                onClick={() => handleMobileAction(onOverview)}
              >
                <Grid2x2 className="size-4" />
              </MobileBarButton>`,
    ],
  ]) {
    transformed = replaceRequiredIn(
      transformed,
      mobileButton,
      `              {bar.shows('${id}') && (
${mobileButton
  .split("\n")
  .map((line) => `  ${line}`)
  .join("\n")}
              )}`,
      `presenter bar mobile ${id}`,
    );
  }

  // The narrow bar's divider only separates something from something.
  transformed = replaceRequiredIn(
    transformed,
    "              <MobileDivider />\n              {bar.shows('overview') && (",
    "              {(bar.shows('overview') || (allowExit && bar.shows('exit'))) && <MobileDivider />}\n              {bar.shows('overview') && (",
    "presenter bar mobile divider",
  );

  // The narrow bar's exit sits inside its own `allowExit` guard, so the
  // preference joins that condition instead of nesting another expression.
  transformed = replaceRequiredIn(
    transformed,
    `              {allowExit && (
                <MobileBarButton
                  label={t.present.exitAria}`,
    `              {allowExit && bar.shows('exit') && (
                <MobileBarButton
                  label={t.present.exitAria}`,
    "presenter bar mobile exit",
  );

  // The narrow bar gets its own way in, or a writer who hides something in a
  // narrow window has no way back on that bar.
  transformed = replaceRequiredIn(
    transformed,
    `              {allowExit && bar.shows('exit') && (
                <MobileBarButton
                  label={t.present.exitAria}
                  onClick={() => handleMobileAction(onExit)}
                >
                  <LogOut className="size-4" />
                </MobileBarButton>
              )}`,
    `              {allowExit && bar.shows('exit') && (
                <MobileBarButton
                  label={t.present.exitAria}
                  onClick={() => handleMobileAction(onExit)}
                >
                  <LogOut className="size-4" />
                </MobileBarButton>
              )}
              <MobileDivider />
              <div className="relative flex">
                <MobileBarButton
                  label={t.present.customizeAria}
                  onClick={() => setCustomizeOpen((open) => !open)}
                >
                  <Settings2 className="size-4" />
                </MobileBarButton>
                {checklist}
              </div>`,
    "presenter bar mobile customize",
  );

  const tail = `function BarButton({`;
  requireContract(transformed, [tail], "presenter bar button");
  return transformed.replace(tail, `${CHECKLIST_COMPONENTS}\n${tail}`);
}

function replaceRequiredIn(source, before, after, contract) {
  requireContract(source, [before], contract);
  return source.replace(before, after);
}

/** The shortest form of a bar control's name, for a checklist row. */
const CHECKLIST_COMPONENTS = `type BarEntry = { id: string; node: React.ReactNode };

type BarGroup = { key: string; entries: BarEntry[] };

/** A control's name without the keyboard hint the tooltip carries. */
function barButtonName(label: string) {
  return label.replace(/\\s*\\([^)]*\\)\\s*$/, '');
}

/**
 * The checklist of the bar's own buttons: ticked while drawn, cleared while
 * hidden, with Show all to restore every one. Rows are real buttons with a
 * checkbox role, so Space and Enter toggle them, and the arrow keys, Home and
 * End walk the list. Escape closes the checklist rather than the presentation.
 */
function PresentBarChecklist({
  names,
  hidden,
  onToggle,
  onShowAll,
  onClose,
}: {
  names: { id: string; name: string }[];
  hidden: string[];
  onToggle: (id: string) => void;
  onShowAll: () => void;
  onClose: () => void;
}) {
  const t = useLocale();
  const listRef = useRef<HTMLDivElement>(null);
  const firstRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    firstRef.current?.focus();
  }, []);

  const move = (event: React.KeyboardEvent, to: number | 'first' | 'last') => {
    const rows = Array.from(
      listRef.current?.querySelectorAll<HTMLButtonElement>('[role="checkbox"]') ?? [],
    );
    if (rows.length === 0) return;
    const current = rows.indexOf(document.activeElement as HTMLButtonElement);
    const index =
      to === 'first' ? 0 : to === 'last' ? rows.length - 1 : (current + to + rows.length) % rows.length;
    event.preventDefault();
    event.stopPropagation();
    rows[index]?.focus();
  };

  const handleKeys = (event: React.KeyboardEvent) => {
    switch (event.key) {
      case 'ArrowDown':
        move(event, 1);
        break;
      case 'ArrowUp':
        move(event, -1);
        break;
      case 'Home':
        move(event, 'first');
        break;
      case 'End':
        move(event, 'last');
        break;
      case ' ':
      case 'Spacebar':
      case 'Enter': {
        // Space and Enter are the projection's own forward keys, so they never
        // leave the checklist. A row toggles; anywhere else (Show all) keeps
        // its own button behaviour.
        event.stopPropagation();
        const row = document.activeElement as HTMLElement | null;
        const id = row?.dataset.barButton;
        if (!id) break;
        event.preventDefault();
        onToggle(id);
        break;
      }
      case 'Escape':
        event.preventDefault();
        event.stopPropagation();
        onClose();
        // Hand focus back to the entry that opened this, which stays mounted.
        listRef.current?.parentElement?.querySelector('button')?.focus();
        break;
      default:
        break;
    }
  };

  return (
    <div
      ref={listRef}
      role="group"
      aria-label={t.present.customizeTitle}
      onKeyDown={handleKeys}
      onClick={(event) => event.stopPropagation()}
      onPointerDown={(event) => event.stopPropagation()}
      className="absolute right-0 bottom-full z-50 mb-2 w-64 rounded-xl border border-white/10 bg-black/85 p-1.5 text-white/85 shadow-[0_8px_30px_-8px_oklch(0_0_0/0.7)] backdrop-blur-md"
    >
      <p className="px-2 pt-1.5 pb-1 text-[10px] tracking-[0.12em] uppercase text-white/50">
        {t.present.customizeTitle}
      </p>
      {names.map(({ id, name }, index) => (
        <button
          key={id}
          ref={index === 0 ? firstRef : undefined}
          type="button"
          role="checkbox"
          data-bar-button={id}
          aria-checked={!hidden.includes(id)}
          onClick={(event) => {
            event.stopPropagation();
            onToggle(id);
          }}
          className="flex w-full items-center gap-2.5 rounded-lg px-2 py-1.5 text-left text-[12px] text-white/85 transition-colors duration-150 hover:bg-white/10 focus-visible:bg-white/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/35"
        >
          <span
            aria-hidden
            className={cn(
              'flex size-4 shrink-0 items-center justify-center rounded-[4px] border transition-colors duration-150',
              hidden.includes(id)
                ? 'border-white/25 text-transparent'
                : 'border-[var(--brand,#e5484d)] bg-[var(--brand,#e5484d)] text-white',
            )}
          >
            <Check className="size-3" strokeWidth={3} />
          </span>
          <span className="truncate">{name}</span>
        </button>
      ))}
      <div aria-hidden className="my-1 h-px bg-white/10" />
      <button
        type="button"
        onClick={(event) => {
          event.stopPropagation();
          onShowAll();
        }}
        className="w-full rounded-lg px-2 py-1.5 text-left text-[12px] text-white/85 transition-colors duration-150 hover:bg-white/10 focus-visible:bg-white/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/35"
      >
        {t.present.showAll}
      </button>
      <p className="px-2 pt-1 pb-1 text-[10.5px] leading-relaxed text-white/45">
        {t.present.customizeHint}
      </p>
    </div>
  );
}

/**
 * The writer's hidden buttons, read from the runtime's state file once per
 * presentation. A save adopts the server's answer, which is the normalized
 * list, so the bar never renders an id this build cannot hide.
 */
function usePresentBarVisibility() {
  const [hidden, setHidden] = useState<string[]>([]);
  useEffect(() => {
    let disposed = false;
    fetch('/__lattice/present-bar', { credentials: 'same-origin' })
      .then((response) => (response.ok ? response.json() : null))
      .then((body) => {
        if (!disposed && Array.isArray(body?.hidden)) setHidden(body.hidden);
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
    };
  }, []);
  const save = useCallback((next: string[]) => {
    setHidden(next);
    fetch('/__lattice/present-bar', {
      method: 'POST',
      credentials: 'same-origin',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ hidden: next }),
    })
      .then((response) => (response.ok ? response.json() : null))
      .then((body) => {
        if (Array.isArray(body?.hidden)) setHidden(body.hidden);
      })
      .catch(() => undefined);
  }, []);
  const shows = useCallback((id: string) => !hidden.includes(id), [hidden]);
  return { hidden, shows, save };
}`;
