/**
 * The spreadsheet commands ⌘K lists while a sheet is in front, for both apps:
 * the classic palette reads this list here, and the sheet island sends it to
 * the native one (gpui/islands/sheet/main.tsx). The editor in front runs them
 * (`registerSpreadsheetCommandRunner`). This module stays free of Univer: the
 * classic app loads it with its command table.
 *
 * Paste value and the other paste specials are left out. They read the system
 * clipboard, which a web view allows only for a press inside the page; refused,
 * Univer pastes whatever was last copied in the sheet instead.
 */
import type { MessageDescriptor } from "@lingui/core";
import { msg } from "@lingui/core/macro";

export type SpreadsheetCommand = {
  id: string;
  label: MessageDescriptor;
  /** What else finds it, in both languages whatever the interface speaks. */
  keywords: string;
  /** Univer's command, and what it is given. Without one, the editor does it itself. */
  univer?: string;
  params?: object;
};

const command = (id: string, label: MessageDescriptor, keywords: string, univer?: string, params?: object): SpreadsheetCommand =>
  ({ id, label, keywords, univer, params });

const sheet = (name: string) => `sheet.command.${name}`;
const align = (value: 1 | 2 | 3) => ({ value });
const formula = (name: string) => ["formula-ui.operation.insert-function", { value: name }] as const;

// The names are the spreadsheet's own (Univer's menus), under their own
// context: Markdown's Bold and Align left are worded differently.
/* eslint-disable lingui/no-unlocalized-strings -- search words and Univer command ids */
export const SPREADSHEET_COMMANDS: readonly SpreadsheetCommand[] = [
  command("bold", msg({ message: "Bold", context: "spreadsheet" }), "bold 加粗 粗体", sheet("set-range-bold")),
  command("italic", msg({ message: "Italic", context: "spreadsheet" }), "italic 斜体", sheet("set-range-italic")),
  command("underline", msg({ message: "Underline", context: "spreadsheet" }), "underline 下划线", sheet("set-range-underline")),
  command("strikethrough", msg({ message: "Strikethrough", context: "spreadsheet" }), "strikethrough 删除线 中划线", sheet("set-range-stroke")),
  command("align-left", msg({ message: "Align left", context: "spreadsheet" }), "align left 左对齐 靠左", sheet("set-horizontal-text-align"), align(1)),
  command("align-center", msg({ message: "Align center", context: "spreadsheet" }), "align center 居中对齐", sheet("set-horizontal-text-align"), align(2)),
  command("align-right", msg({ message: "Align right", context: "spreadsheet" }), "align right 右对齐 靠右", sheet("set-horizontal-text-align"), align(3)),
  command("wrap-text", msg({ message: "Wrap text", context: "spreadsheet" }), "wrap text 自动换行 文本换行"),
  command("shrink-to-fit", msg({ message: "Shrink to fit", context: "spreadsheet" }), "shrink to fit 缩小字体填充", sheet("set-shrink-to-fit")),
  command("merge", msg({ message: "Merge all", context: "spreadsheet" }), "merge cells 合并单元格 全部合并", sheet("add-worksheet-merge-all")),
  command("unmerge", msg({ message: "Cancel merge", context: "spreadsheet" }), "unmerge cells 取消合并 拆分单元格", sheet("remove-worksheet-merge")),
  command("percent", msg({ message: "Percentage", context: "spreadsheet" }), "percent percentage % 百分比 百分号", sheet("numfmt.set.percent")),
  command("currency", msg({ message: "Currency", context: "spreadsheet" }), "currency money 货币 金额", sheet("numfmt.set.currency")),
  command("more-decimals", msg({ message: "Increase decimal places", context: "spreadsheet" }), "increase add decimal places 增加小数位数", sheet("numfmt.add.decimal.command")),
  command("fewer-decimals", msg({ message: "Decrease decimal places", context: "spreadsheet" }), "decrease remove decimal places 减少小数位数", sheet("numfmt.subtract.decimal.command")),
  command("sum", msg({ message: "Sum", context: "spreadsheet" }), "sum total 求和 总和 合计", ...formula("SUM")),
  command("average", msg({ message: "Average", context: "spreadsheet" }), "average mean 平均值 均值", ...formula("AVERAGE")),
  command("count", msg({ message: "Count", context: "spreadsheet" }), "count 计数", ...formula("COUNT")),
  command("max", msg({ message: "Max", context: "spreadsheet" }), "max maximum 最大值", ...formula("MAX")),
  command("min", msg({ message: "Min", context: "spreadsheet" }), "min minimum 最小值", ...formula("MIN")),
  command("insert-row-above", msg({ message: "Insert row above", context: "spreadsheet" }), "insert row above before 插入行 上方插入行 在上方插入行", sheet("insert-multi-rows-above")),
  command("insert-row-below", msg({ message: "Insert row below", context: "spreadsheet" }), "insert row below after 插入行 下方插入行 在下方插入行", sheet("insert-multi-rows-after")),
  command("insert-column-left", msg({ message: "Insert column left", context: "spreadsheet" }), "insert column left before 插入列 左侧插入列 在左侧插入列", sheet("insert-multi-cols-before")),
  command("insert-column-right", msg({ message: "Insert column right", context: "spreadsheet" }), "insert column right after 插入列 右侧插入列 在右侧插入列", sheet("insert-multi-cols-right")),
  command("delete-rows", msg({ message: "Delete selected rows", context: "spreadsheet" }), "delete remove row rows 删除行 删除选中行", sheet("remove-row-confirm")),
  command("delete-columns", msg({ message: "Delete selected columns", context: "spreadsheet" }), "delete remove column columns 删除列 删除选中列", sheet("remove-col-confirm")),
  command("clear-contents", msg({ message: "Clear contents", context: "spreadsheet" }), "clear contents 清除内容 清空", sheet("clear-selection-content")),
  command("clear-formats", msg({ message: "Clear formats", context: "spreadsheet" }), "clear formats formatting 清除格式", sheet("clear-selection-format")),
  command("freeze-first-row", msg({ message: "Freeze first row", context: "spreadsheet" }), "freeze first top row header 冻结首行 冻结表头", sheet("set-first-row-frozen")),
  command("freeze-first-column", msg({ message: "Freeze first column", context: "spreadsheet" }), "freeze first column 冻结首列", sheet("set-first-column-frozen")),
  command("freeze-selection", msg({ message: "Freeze to active cell", context: "spreadsheet" }), "freeze panes selection 冻结窗格 冻结至活动单元格", sheet("set-selection-frozen")),
  command("unfreeze", msg({ message: "Cancel freeze", context: "spreadsheet" }), "unfreeze cancel freeze 取消冻结", sheet("cancel-frozen")),
  command("calculation-options", msg({ message: "Calculation options", context: "spreadsheet" }), "calculation options iterative circular 计算选项 迭代计算 循环引用", "sheets-formula-ui.operation.calculation-options"),
  command("export-excel", msg`Export Excel`, "export excel xlsx download 导出 Excel"),
];
/* eslint-enable lingui/no-unlocalized-strings */

export const spreadsheetCommandId = (id: string) => `sheet-${id}`;

/** The open editors that can run a command, by path: the one in front answers. */
const runners = new Map<string, (id: string) => void>();

export function registerSpreadsheetCommandRunner(path: string, run: (id: string) => void): () => void {
  runners.set(path, run);
  return () => { if (runners.get(path) === run) runners.delete(path); };
}

export function runSpreadsheetCommand(path: string, id: string): void {
  runners.get(path)?.(id);
}
