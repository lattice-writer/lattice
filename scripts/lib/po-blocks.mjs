// Reading and writing `.po` catalogs as blank-line-separated blocks that keep
// their own text, so rewriting a catalog changes only the entries a caller
// touched. Keys are (msgid, msgctxt), the pair Lingui and the GPUI app's
// `lattice-i18n` crate look a translation up by.

function unquote(quoted) {
  const escapes = { n: "\n", t: "\t", r: "\r" };
  return quoted.slice(1, -1).replace(/\\(.)/g, (_, char) => escapes[char] ?? char);
}

function quote(text) {
  return `"${text.replace(/\\/g, "\\\\").replace(/"/g, "\\\"").replace(/\n/g, "\\n").replace(/\t/g, "\\t").replace(/\r/g, "\\r")}"`;
}

function fieldValue(lines, keyword) {
  const start = lines.findIndex((line) => line.startsWith(`${keyword} "`));
  if (start === -1) return undefined;
  let value = unquote(lines[start].slice(keyword.length + 1));
  for (let index = start + 1; index < lines.length && lines[index].startsWith("\""); index++) {
    value += unquote(lines[index]);
  }
  return value;
}

/** The blocks of a catalog: `{ text, msgid, msgctxt, msgstr }`, the header (empty msgid, no context) included. */
export function parseBlocks(text) {
  const body = text.replace(/\r\n/g, "\n").replace(/\n+$/, "");
  if (body.trim() === "") return [];
  return body.split(/\n\n+/).map((block) => {
    const lines = block.split("\n");
    const msgid = fieldValue(lines, "msgid");
    if (msgid === undefined) throw new Error(`a block without msgid:\n${block}`);
    return {
      text: block,
      msgid,
      msgctxt: fieldValue(lines, "msgctxt") ?? "",
      msgstr: fieldValue(lines, "msgstr") ?? "",
    };
  });
}

export const isHeader = (block) => block.msgid === "" && block.msgctxt === "";

export const keyOf = (block) => JSON.stringify([block.msgid, block.msgctxt]);

/** Byte order of the UTF-8 text, which is how Rust's `String` orders and what the crate's sort test asserts. */
export function compareKeys(a, b) {
  return Buffer.compare(Buffer.from(a.msgid), Buffer.from(b.msgid))
    || Buffer.compare(Buffer.from(a.msgctxt), Buffer.from(b.msgctxt));
}

/** The block for a new entry, in the layout the GPUI catalogs use. */
export function renderEntry({ ref, msgid, msgctxt = "", msgstr }) {
  const lines = [];
  if (ref) lines.push(`#: ${ref}`);
  if (msgctxt) lines.push(`msgctxt ${quote(msgctxt)}`);
  lines.push(`msgid ${quote(msgid)}`, `msgstr ${quote(msgstr)}`);
  return { text: lines.join("\n"), msgid, msgctxt, msgstr };
}

/** Header first, then entries sorted by (msgid, msgctxt); the sort is stable. */
export function sortBlocks(blocks) {
  return [...blocks].sort((a, b) => Number(isHeader(b)) - Number(isHeader(a)) || compareKeys(a, b));
}

export function renderBlocks(blocks) {
  return blocks.length === 0 ? "" : `${blocks.map((block) => block.text).join("\n\n")}\n`;
}
