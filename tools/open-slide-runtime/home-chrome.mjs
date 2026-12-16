// The embedded home screen's chrome: Lattice's own commands in the ⌘K menu,
// no redundant page header, a denser slide grid, and a sidebar the writer can
// resize. Split out of server.mjs, which stages the whole runtime.

import { moduleFilePath, replaceRequired, requireContract } from "./patch-contract.mjs";

export function transformOpenSlideHomeChrome(source, id) {
  const modulePath = moduleFilePath(id);
  let transformed = source;
  const remove = (fragment) => {
    transformed = replaceRequired(transformed, fragment, "", "home chrome");
  };
  const removeRange = (start, end) => {
    const startIndex = transformed.indexOf(start);
    const endIndex = transformed.indexOf(end, startIndex + start.length);
    if (startIndex < 0 || endIndex < 0) {
      throw new Error("Open Slide's home chrome contract changed");
    }
    transformed = transformed.slice(0, startIndex) + transformed.slice(endIndex);
  };

  if (modulePath.endsWith("/@open-slide/core/src/app/routes/home.tsx")) {
    const spaciousGrid = "grid grid-cols-[repeat(auto-fill,minmax(240px,1fr))] gap-x-6 gap-y-9 md:grid-cols-[repeat(auto-fill,minmax(300px,1fr))]";
    requireContract(transformed, [spaciousGrid], "home content");
    // V2 already uses compact section titles; only the card density needs an override.
    return transformed
      .replace(
        spaciousGrid,
        "grid grid-cols-[repeat(auto-fill,minmax(200px,1fr))] gap-x-4 gap-y-7 md:grid-cols-[repeat(auto-fill,minmax(220px,1fr))]",
      );
  }

  if (modulePath.endsWith("/@open-slide/core/src/app/routes/home-shell.tsx")) {
    remove("import { Menu } from 'lucide-react';\n");
    remove("import { LanguageToggle } from '@/components/language-toggle';\n");
    remove("import { ThemeToggle } from '@/components/theme-toggle';\n");
    remove(`import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
`);
    remove("import { CommandMenuTrigger } from '../components/command/command-menu';\n");
    remove("import { HomeCommandMenu } from '../components/command/home-command-menu';\n");
    remove("import { SystemViewIcon } from '../components/sidebar/folder-item';\n");
    remove(`  const [commandOpen, setCommandOpen] = useState(false);
  const openCommandMenu = useCallback(() => setCommandOpen(true), []);

`);
    remove("          onOpenCommandMenu={openCommandMenu}\n");
    removeRange(
      "          <div className=\"flex items-center justify-between border-b border-hairline bg-sidebar px-4 py-3 md:hidden\">\n",
      "          <div\n            className={cn(\n",
    );
    remove(`
      <HomeCommandMenu
        open={commandOpen}
        onOpenChange={setCommandOpen}
        folders={manifest.folders}
        titleMap={titleMap}
        onSelectView={selectFolder}
      />
`);
    const reactImport = "import { useCallback, useEffect, useMemo, useState } from 'react';\n";
    const resizableReactImport = "import { type KeyboardEvent as ReactKeyboardEvent, type PointerEvent as ReactPointerEvent, type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from 'react';\n";
    const homeShellStart = "export function HomeShell() {";
    const sidebarStart = "      <div className=\"hidden md:block\">\n        <Sidebar\n";
    const sidebarEnd = "        />\n      </div>\n\n      <div className=\"relative flex min-w-0 flex-1 flex-col md:py-2 md:pr-2\">";
    requireContract(transformed, [
      reactImport,
      homeShellStart,
      sidebarStart,
      sidebarEnd,
    ], "home layout");
    const resizableSidebar = `const HOME_SIDEBAR_WIDTH_STORAGE_KEY = 'open-slide:home-sidebar-width';
const DEFAULT_HOME_SIDEBAR_WIDTH = 264;
const MIN_HOME_SIDEBAR_WIDTH = 200;
const MAX_HOME_SIDEBAR_WIDTH = 480;
const HOME_SIDEBAR_RESIZE_LABELS: Record<string, string> = {
  en: 'Resize sidebar',
  'zh-CN': '调整侧边栏宽度',
  'zh-TW': '調整側邊欄寬度',
  ja: 'サイドバーの幅を調整',
};

function readStoredHomeSidebarWidth(): number {
  if (typeof window === 'undefined') return DEFAULT_HOME_SIDEBAR_WIDTH;
  const raw = window.localStorage.getItem(HOME_SIDEBAR_WIDTH_STORAGE_KEY);
  const parsed = raw == null ? Number.NaN : Number(raw);
  if (!Number.isFinite(parsed)) return DEFAULT_HOME_SIDEBAR_WIDTH;
  return Math.min(MAX_HOME_SIDEBAR_WIDTH, Math.max(MIN_HOME_SIDEBAR_WIDTH, parsed));
}

function ResizableHomeSidebar({ children }: { children: ReactNode }) {
  const t = useLocale();
  const [width, setWidth] = useState<number>(readStoredHomeSidebarWidth);
  const [resizing, setResizing] = useState(false);
  const dragRef = useRef<{ startX: number; startWidth: number } | null>(null);

  useEffect(() => {
    window.localStorage.setItem(HOME_SIDEBAR_WIDTH_STORAGE_KEY, String(width));
  }, [width]);

  useEffect(() => {
    if (!resizing) return;
    const previousCursor = document.body.style.cursor;
    const previousUserSelect = document.body.style.userSelect;
    document.body.style.cursor = 'col-resize';
    document.body.style.userSelect = 'none';
    return () => {
      document.body.style.cursor = previousCursor;
      document.body.style.userSelect = previousUserSelect;
    };
  }, [resizing]);

  const stopResize = () => {
    dragRef.current = null;
    setResizing(false);
  };

  const onPointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    dragRef.current = { startX: event.clientX, startWidth: width };
    setResizing(true);
  };

  const onPointerMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (!dragRef.current) return;
    const next = dragRef.current.startWidth + event.clientX - dragRef.current.startX;
    setWidth(Math.min(MAX_HOME_SIDEBAR_WIDTH, Math.max(MIN_HOME_SIDEBAR_WIDTH, next)));
  };

  const onPointerUp = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    stopResize();
  };

  const onKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    const step = event.shiftKey ? 32 : 8;
    if (event.key === 'ArrowLeft') {
      event.preventDefault();
      event.stopPropagation();
      setWidth((current) => Math.max(MIN_HOME_SIDEBAR_WIDTH, current - step));
    } else if (event.key === 'ArrowRight') {
      event.preventDefault();
      event.stopPropagation();
      setWidth((current) => Math.min(MAX_HOME_SIDEBAR_WIDTH, current + step));
    } else if (event.key === 'Home') {
      event.preventDefault();
      event.stopPropagation();
      setWidth(DEFAULT_HOME_SIDEBAR_WIDTH);
    }
  };

  return (
    <div className="relative hidden shrink-0 md:block" style={{ width }}>
      {children}
      <div
        role="separator"
        aria-orientation="vertical"
        aria-label={HOME_SIDEBAR_RESIZE_LABELS[t.id] ?? HOME_SIDEBAR_RESIZE_LABELS.en}
        aria-valuenow={width}
        aria-valuemin={MIN_HOME_SIDEBAR_WIDTH}
        aria-valuemax={MAX_HOME_SIDEBAR_WIDTH}
        tabIndex={0}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={onPointerUp}
        onLostPointerCapture={stopResize}
        onKeyDown={onKeyDown}
        onDoubleClick={() => setWidth(DEFAULT_HOME_SIDEBAR_WIDTH)}
        className={cn(
          'group/resize absolute inset-y-0 right-0 z-20 w-1.5 translate-x-1/2 cursor-col-resize touch-none outline-none',
          'focus-visible:bg-brand/20',
        )}
      >
        <span
          aria-hidden
          className={cn(
            'pointer-events-none absolute inset-y-0 left-1/2 w-px -translate-x-1/2 bg-brand opacity-0 transition-opacity duration-150',
            'group-hover/resize:opacity-100 group-focus-visible/resize:opacity-100',
            resizing && 'opacity-100',
          )}
        />
      </div>
    </div>
  );
}

`;
    return transformed
      .replace(reactImport, resizableReactImport)
      .replace(homeShellStart, `${resizableSidebar}${homeShellStart}`)
      .replace(sidebarStart, "      <ResizableHomeSidebar>\n        <Sidebar\n")
      .replace(sidebarEnd, sidebarEnd.replace("</div>", "</ResizableHomeSidebar>"));
  }

  if (modulePath.endsWith("/@open-slide/core/src/app/components/sidebar/sidebar.tsx")) {
    remove("import logo from '@/assets/open-slide.svg';\n");
    remove("import { COMMAND_MENU_SHORTCUT } from '../command/command-menu';\n");
    remove("import { SidebarFooter } from './sidebar-footer';\n");
    remove("  onOpenCommandMenu,\n");
    remove("  onOpenCommandMenu: () => void;\n");
    removeRange(
      "      <div className=\"flex select-none items-center gap-2.5 px-4 pt-4 pb-3\">\n",
      "      <div className=\"space-y-0.5 px-2\">\n",
    );
    remove("      <SidebarFooter />\n");
    const fixedWidth = "relative flex h-full w-[16.5rem] shrink-0 flex-col";
    const navigationStart = "      <div className=\"space-y-0.5 px-2\">\n";
    requireContract(transformed, [fixedWidth, navigationStart], "home layout");
    return transformed
      .replace(fixedWidth, "relative flex h-full w-full shrink-0 flex-col")
      .replace(navigationStart, "      <div className=\"space-y-0.5 px-2 pt-3\">\n");
  }

  if (modulePath.endsWith("/@open-slide/core/src/app/components/command/command-menu.tsx")) {
    remove(`import {
  ArrowUpCircle,
  Check,
  Languages,
  Loader2,
  Monitor,
  Moon,
  RotateCw,
  Search,
  Sparkles,
  Sun,
} from 'lucide-react';
`);
    transformed = "import { Check, Loader2, RotateCw, Search } from 'lucide-react';\n" + transformed;
    remove("import { useTheme } from 'next-themes';\n");
    remove("import { LOCALE_OPTIONS, setLocale } from '@/lib/locale-store';\n");
    remove("import { format, useLocale } from '@/lib/use-locale';\n");
    // Lattice never offers to update the editor it bundles (update-check-patch.mjs).
    remove("import { isUpdateLocked, openWhatsNew, startUpdate, useUpdate } from '@/lib/use-update';\n");
    remove("  const { latest } = useUpdate();\n");
    transformed = replaceRequired(transformed, "if (event.repeat || isUpdateLocked()) return;", "if (event.repeat) return;", "home chrome");
    removeRange(
      "    if (import.meta.env.DEV && latest) {\n",
      "    if (import.meta.env.DEV && canRestart) {\n",
    );
    transformed = transformed.replace(
      "import { useRestartServer } from '@/lib/use-restart-server';\n",
      "import { useLocale } from '@/lib/use-locale';\nimport { useRestartServer } from '@/lib/use-restart-server';\n",
    );
    remove("  const { theme, setTheme } = useTheme();\n");
    remove(`    const appearance: CommandSpec[] = [
      {
        id: 'theme-light',
        label: format(t.commandMenu.themeItem, { name: t.themeToggle.light }),
        icon: <Sun />,
        keywords: ['theme', 'light', 'appearance'],
        active: theme === 'light',
        run: () => setTheme('light'),
      },
      {
        id: 'theme-dark',
        label: format(t.commandMenu.themeItem, { name: t.themeToggle.dark }),
        icon: <Moon />,
        keywords: ['theme', 'dark', 'appearance'],
        active: theme === 'dark',
        run: () => setTheme('dark'),
      },
      {
        id: 'theme-system',
        label: format(t.commandMenu.themeItem, { name: t.themeToggle.system }),
        icon: <Monitor />,
        keywords: ['theme', 'system', 'appearance'],
        active: theme === 'system',
        run: () => setTheme('system'),
      },
      ...LOCALE_OPTIONS.map((option) => ({
        id: \`locale-\${option.id}\`,
        label: format(t.commandMenu.languageItem, { name: option.label }),
        icon: <Languages />,
        keywords: ['language', 'locale', option.id],
        active: t.id === option.id,
        run: () => setLocale(option.id),
      })),
    ];

`);
    remove("      { id: 'appearance', heading: t.commandMenu.groupAppearance, items: appearance },\n");
    const dependencies = "  }, [t, theme, setTheme, canRestart, restarting, restartServer, latest]);\n";
    requireContract(transformed, [dependencies], "home chrome");
    return transformed.replace(
      dependencies,
      "  }, [t, canRestart, restarting, restartServer]);\n",
    );
  }

  return null;
}
