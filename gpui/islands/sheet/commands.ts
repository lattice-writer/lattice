/**
 * The sheet's ⌘K commands, for the native palette: the page sends the list in
 * the interface language and runs the one chosen (`structured.rs`).
 */
import { useEffect } from "react";
import { useLingui } from "@lingui/react";
import {
  SPREADSHEET_COMMANDS, runSpreadsheetCommand, spreadsheetCommandId,
} from "../../../src/editor/spreadsheet/spreadsheet-commands";
import { host } from "../shared/host";

export function SheetCommands({ path }: { path: string }) {
  const { i18n } = useLingui();
  const { locale } = i18n;
  useEffect(() => {
    host().post("doc:commands", {
      commands: SPREADSHEET_COMMANDS.map(({ id, label, keywords }) => ({ id: spreadsheetCommandId(id), run: id, label: i18n._(label), keywords })),
    });
  }, [i18n, locale]);
  useEffect(() => host().on("doc:command", (payload) => runSpreadsheetCommand(path, (payload as { run: string }).run)), [path]);
  return null;
}
