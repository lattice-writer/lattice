import { useEffect, useReducer } from "react";
import { useLingui } from "@lingui/react/macro";
import { invoke } from "@tauri-apps/api/core";
import { Button } from "../components/ui/button";
import { Input } from "../components/ui/input";
import { SettingsSectionHeader } from "../components/ui/settings-section-header";
import { SettingsGroup, SettingsRow } from "../components/ui/settings-row";
import { SwitchField } from "../components/ui/switch-field";
import { hostPlatform } from "../platform/host-platform";
import {
  DEFAULT_TERMINAL_SETTINGS,
  TERMINAL_FONT_SIZE_RANGE,
  TERMINAL_LINE_HEIGHT_RANGE,
  TERMINAL_SCROLLBACK_RANGE,
  normalizeTerminalSettings,
  useTerminalSettings,
  type TerminalCursor,
  type TerminalMode,
  type TerminalScheme,
  type TerminalStart,
} from "../terminal/terminal-settings";
import { SelectRow, SliderRow } from "./settings-controls";

type ShellList = { loginShell: string; choices: Array<{ label: string; program: string }> };

const replaceShells = (_: ShellList | null, next: ShellList) => next;

/* eslint-disable lingui/no-unlocalized-strings -- select values and product names */
const LOGIN = "__login";
const CUSTOM = "__custom";

/** The shells this computer has, read from the host once the page opens. */
function useShells(): ShellList | null {
  const [shells, setShells] = useReducer(replaceShells, null);
  useEffect(() => {
    let current = true;
    void invoke<ShellList>("terminal_shell_choices")
      .then((list) => {
        if (current) setShells(list);
      })
      .catch(() => {});
    return () => { current = false; };
  }, []);
  return shells;
}

export function TerminalSettingsPane() {
  const { t } = useLingui();
  const [settings, setSettings] = useTerminalSettings();
  const shells = useShells();
  const update = (patch: Partial<typeof settings>) => setSettings(normalizeTerminalSettings({ ...settings, ...patch }));
  const mac = hostPlatform() === "mac";
  const appliesToNew = t`Applies to terminals you open from now on.`;
  const shellChoice = settings.shellCustom ? CUSTOM : settings.shell || LOGIN;
  const shellOptions: Record<string, string> = {
    [LOGIN]: shells ? t`Login shell (${shells.loginShell})` : t`Login shell`,
    ...Object.fromEntries((shells?.choices ?? []).map(({ program, label }) => [program, label])),
    [CUSTOM]: t`Custom…`,
  };
  const schemes: Record<TerminalScheme, string> = {
    follow: t`Follow the code theme`,
    vscode: "VS Code", github: "GitHub", one: "One", solarized: "Solarized", catppuccin: "Catppuccin",
    "tokyo-night": "Tokyo Night", dracula: "Dracula", nord: "Nord", monokai: "Monokai",
  };
  const modes: Record<TerminalMode, string> = { app: t`Match app`, light: t`Light`, dark: t`Dark` };
  const cursors: Record<TerminalCursor, string> = { bar: t`Bar`, block: t`Block`, underline: t`Underline` };
  const starts: Record<TerminalStart, string> = { project: t`Project folder`, home: t`Home folder`, custom: t`Custom folder…` };
  return (
    <div className="settings-section terminal-settings">
      <SettingsSectionHeader
        title={t`Terminal`}
        description={t`How the Terminal panel looks, which shell it starts and how it behaves.`}
      />
      <SettingsGroup title={t`Appearance`}>
        <SelectRow
          data-setting="terminal-scheme"
          label={t`Colour scheme`}
          value={settings.scheme}
          options={schemes}
          onChange={(scheme) => update({ scheme })}
        />
        <SelectRow
          data-setting="terminal-mode"
          label={t`Light or dark`}
          description={t`Following the code theme, a form the theme has no terminal colours for uses VS Code’s.`}
          value={settings.mode}
          options={modes}
          onChange={(mode) => update({ mode })}
        />
        <SwitchField
          data-setting="terminal-contrast"
          label={t`Higher contrast`}
          description={t`Lift a program’s colours until they read clearly on the background.`}
          checked={settings.higherContrast}
          onChange={(higherContrast) => update({ higherContrast })}
        />
      </SettingsGroup>
      <SettingsGroup title={t`Font`}>
        <SettingsRow data-setting="terminal-font" htmlFor="terminal-font-family" label={t`Font family`} description={t`Empty follows the source editor’s font.`}>
          <Input
            id="terminal-font-family"
            controlSize="compact"
            value={settings.fontFamily}
            placeholder={t`Editor font`}
            onChange={(event) => update({ fontFamily: event.target.value })}
          />
        </SettingsRow>
        <SliderRow
          id="terminal-font-size"
          data-setting="terminal-font-size"
          label={t`Font size`}
          min={TERMINAL_FONT_SIZE_RANGE[0]}
          max={TERMINAL_FONT_SIZE_RANGE[1]}
          unit=" px"
          value={settings.fontSize}
          onChange={(fontSize) => update({ fontSize })}
        />
        <SliderRow
          id="terminal-line-height"
          data-setting="terminal-line-height"
          label={t`Line height`}
          min={TERMINAL_LINE_HEIGHT_RANGE[0]}
          max={TERMINAL_LINE_HEIGHT_RANGE[1]}
          step={0.05}
          value={settings.lineHeight}
          format={(value) => value.toFixed(2)}
          onChange={(lineHeight) => update({ lineHeight })}
        />
        <SwitchField
          data-setting="terminal-ligatures"
          label={t`Ligatures`}
          description={t`Draws with the slower text renderer, since the GPU one cannot join letters.`}
          checked={settings.ligatures}
          onChange={(ligatures) => update({ ligatures })}
        />
      </SettingsGroup>
      <SettingsGroup title={t`Cursor`}>
        <SelectRow data-setting="terminal-cursor" label={t`Cursor shape`} value={settings.cursor} options={cursors} onChange={(cursor) => update({ cursor })} />
        <SwitchField data-setting="terminal-cursor-blink" label={t`Cursor blinks`} checked={settings.cursorBlink} onChange={(cursorBlink) => update({ cursorBlink })} />
      </SettingsGroup>
      <SettingsGroup title={t`Shell`}>
        <SelectRow
          data-setting="terminal-shell"
          label={t`Shell`}
          description={appliesToNew}
          value={shellChoice}
          options={shellOptions}
          onChange={(choice) => {
            if (choice === CUSTOM) update({ shellCustom: true });
            else update({ shellCustom: false, shell: choice === LOGIN ? "" : choice, shellArgs: "" });
          }}
        />
        {settings.shellCustom && (
          <>
            <SettingsRow data-setting="terminal-shell-path" htmlFor="terminal-shell-path" label={t`Shell program`} description={t`The full path of a shell.`}>
              <Input id="terminal-shell-path" controlSize="compact" value={settings.shell} onChange={(event) => update({ shell: event.target.value })} />
            </SettingsRow>
            <SettingsRow data-setting="terminal-shell-args" htmlFor="terminal-shell-args" label={t`Arguments`}>
              <Input id="terminal-shell-args" controlSize="compact" value={settings.shellArgs} onChange={(event) => update({ shellArgs: event.target.value })} />
            </SettingsRow>
          </>
        )}
        <SwitchField
          data-setting="terminal-login"
          label={t`Start as a login shell`}
          description={t`Reads your profile, so tools such as conda and pyenv are on the path. Applies to terminals you open from now on.`}
          checked={settings.loginShell}
          onChange={(loginShell) => update({ loginShell })}
        />
        <SelectRow
          data-setting="terminal-start"
          label={t`Start in`}
          description={appliesToNew}
          value={settings.startIn}
          options={starts}
          onChange={(startIn) => update({ startIn })}
        />
        {settings.startIn === "custom" && (
          <SettingsRow data-setting="terminal-start-folder" htmlFor="terminal-start-folder" label={t`Folder`} description={t`A folder that is not there opens the project’s.`}>
            <Input id="terminal-start-folder" controlSize="compact" value={settings.startFolder} onChange={(event) => update({ startFolder: event.target.value })} />
          </SettingsRow>
        )}
      </SettingsGroup>
      <SettingsGroup title={t`Behaviour`}>
        <SettingsRow data-setting="terminal-scrollback" htmlFor="terminal-scrollback" label={t`Scrollback`} description={t`Lines kept above the screen. ${appliesToNew}`}>
          <Input
            id="terminal-scrollback"
            controlSize="compact"
            type="number"
            min={TERMINAL_SCROLLBACK_RANGE[0]}
            max={TERMINAL_SCROLLBACK_RANGE[1]}
            value={settings.scrollback}
            onChange={(event) => update({ scrollback: Number(event.target.value) || DEFAULT_TERMINAL_SETTINGS.scrollback })}
          />
        </SettingsRow>
        <SwitchField
          data-setting="terminal-copy-on-select"
          label={t`Copy on select`}
          description={t`Selecting text copies it.`}
          checked={settings.copyOnSelect}
          onChange={(copyOnSelect) => update({ copyOnSelect })}
        />
        {mac && (
          <SwitchField
            data-setting="terminal-option-meta"
            label={t`Option as Meta`}
            description={t`The Option key sends Escape-prefixed keys, as shells and editors in the terminal expect.`}
            checked={settings.optionAsMeta}
            onChange={(optionAsMeta) => update({ optionAsMeta })}
          />
        )}
      </SettingsGroup>
      <SettingsGroup>
        <SettingsRow data-setting="terminal-reset" label={t`Restore defaults`} description={t`Puts every terminal setting back as it was.`}>
          <Button size="compact" onClick={() => setSettings({ ...DEFAULT_TERMINAL_SETTINGS })}>{t`Restore`}</Button>
        </SettingsRow>
      </SettingsGroup>
    </div>
  );
}
