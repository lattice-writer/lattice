// @vitest-environment node
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync, cpSync, readdirSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { tmpdir } from "node:os";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { addEntries, checkCatalogs } from "./gpui-catalog.mjs";
import { isHeader, keyOf, parseBlocks, renderBlocks } from "./lib/po-blocks.mjs";

// Intent: LATT-794 proposal A, one writer that places entries by
// (msgid, msgctxt), reuses shared Lingui translations and reports conflicts,
// plus a read-only check. The fixtures are the app's real catalogs.
const repo = path.resolve(import.meta.dirname, "..");
const gpuiDir = path.join(repo, "gpui/crates/lattice-i18n/locales/zh-CN");
const read = (file) => parseBlocks(readFileSync(file, "utf8"));
const lingui = new Map(read(path.join(repo, "src/locales/zh-CN/messages.po")).filter((block) => !isHeader(block)).map((block) => [keyOf(block), block]));
const loadGpui = () => new Map(readdirSync(gpuiDir).filter((name) => name.endsWith(".po")).map((name) => [name.slice(0, -3), read(path.join(gpuiDir, name))]));
const keys = (blocks) => blocks.map((block) => [block.msgid, block.msgctxt]);

describe("the catalogs on main", () => {
  it("pass the check", () => {
    expect(checkCatalogs({ gpui: loadGpui(), lingui })).toEqual([]);
  });
});

describe("add", () => {
  const entry = (msgid, msgstr, extra = {}) => ({ msgid, msgstr, ref: "lattice-gpui/src/a.rs", ...extra });

  it("places a new entry between its neighbours and changes nothing else", () => {
    const gpui = loadGpui();
    const before = gpui.get("pdf");
    const { blocks, report } = addEntries({ gpui, lingui, area: "pdf", wanted: [entry("Hide the bookmarks", "隐藏书签")] });
    expect(report.map((item) => item.status)).toEqual(["added"]);
    const index = blocks.findIndex((block) => block.msgid === "Hide the bookmarks");
    expect(blocks[index].text).toBe("#: lattice-gpui/src/a.rs\nmsgid \"Hide the bookmarks\"\nmsgstr \"隐藏书签\"");
    expect(blocks.filter((_, at) => at !== index).map((block) => block.text)).toEqual(before.map((block) => block.text));
    expect(blocks[index - 1].msgid < "Hide the bookmarks" && "Hide the bookmarks" < blocks[index + 1].msgid).toBe(true);
    expect(keys(renderBlocks(blocks).length ? parseBlocks(renderBlocks(blocks)) : [])).toEqual(keys(blocks));
  });

  it("sorts a context after the same source string without one", () => {
    const { blocks } = addEntries({
      gpui: new Map([["x", []]]), lingui: new Map(), area: "x",
      wanted: [entry("Close", "关闭", { msgctxt: "tab" }), entry("Close", "关闭"), entry("Close all", "全部关闭")],
    });
    expect(keys(blocks)).toEqual([["Close", ""], ["Close", "tab"], ["Close all", ""]]);
  });

  it("does not write a string Lingui already translates, and says it is shared", () => {
    expect(lingui.get(keyOf({ msgid: "Save", msgctxt: "" })).msgstr).toBe("保存");
    const gpui = loadGpui();
    const { blocks, report } = addEntries({ gpui, lingui, area: "pdf", wanted: [entry("Save", "保存")] });
    expect(report[0].status).toBe("shared");
    expect(blocks).toEqual(gpui.get("pdf"));
  });

  it("reports a conflict, writing nothing, when the wanted text differs from Lingui's or another file's", () => {
    const gpui = loadGpui();
    const other = gpui.get("menubar").find((block) => block.msgid === "Hide Others");
    expect(other).toBeDefined();
    const { blocks, report } = addEntries({
      gpui, lingui, area: "pdf",
      wanted: [entry("Save", "存储"), entry("Hide Others", `${other.msgstr}吗`, { msgctxt: other.msgctxt })],
    });
    expect(report.map((item) => item.status)).toEqual(["conflict", "conflict"]);
    expect(report[0].note).toContain("保存");
    expect(report[1].note).toContain("menubar.po");
    expect(blocks).toEqual(gpui.get("pdf"));
  });

  it("escapes quotes and line breaks so the entry reads back as written", () => {
    const text = "Say \"hi\"\nagain";
    const { blocks } = addEntries({ gpui: new Map([["x", []]]), lingui: new Map(), area: "x", wanted: [entry(text, "说\"你好\"")] });
    expect(parseBlocks(renderBlocks(blocks))[0]).toMatchObject({ msgid: text, msgstr: "说\"你好\"" });
  });
});

describe("check", () => {
  const withEntry = (area, block) => {
    const gpui = loadGpui();
    gpui.set(area, [...(gpui.get(area) ?? []), block]);
    return checkCatalogs({ gpui, lingui });
  };
  const block = (msgid, msgstr, msgctxt = "") => ({ msgid, msgstr, msgctxt, text: "" });

  it("names an entry out of order", () => {
    const problems = withEntry("pdf", block("A string at the end that sorts first", "排在最后"));
    expect(problems).toHaveLength(1);
    expect(problems[0]).toContain("pdf.po");
    expect(problems[0]).toContain("out of order");
  });

  it("names a string kept in two files", () => {
    const gpui = loadGpui();
    const [first] = gpui.get("pdf");
    gpui.set("welcome", sortedWith(gpui.get("welcome"), first));
    const problems = checkCatalogs({ gpui, lingui });
    expect(problems.some((problem) => problem.includes("is in both pdf.po and welcome.po") || problem.includes("is in both"))).toBe(true);
  });

  it("names a string the Lingui catalog already translates, whether the text matches or not", () => {
    const same = withEntry("zzz-new", block("Save", "保存"));
    expect(same.join("\n")).toContain("repeats the shared Lingui translation");
    const differs = withEntry("zzz-new", block("Save", "存储"));
    expect(differs.join("\n")).toContain("translated differently");
  });

  function sortedWith(blocks, extra) {
    return [...blocks, extra].sort((a, b) => Buffer.compare(Buffer.from(a.msgid), Buffer.from(b.msgid)));
  }
});

describe("the command", () => {
  const script = path.join(repo, "scripts/gpui-catalog.mjs");
  it("--check passes on the repository's catalogs and fails with exit 1 on a broken copy", () => {
    expect(spawnSync("node", [script, "--check"], { cwd: repo }).status).toBe(0);
    const copy = mkdtempSync(path.join(tmpdir(), "gpui-catalog-"));
    mkdirSync(path.join(copy, "scripts/lib"), { recursive: true });
    for (const file of ["scripts/gpui-catalog.mjs", "scripts/lib/po-blocks.mjs"]) cpSync(path.join(repo, file), path.join(copy, file));
    cpSync(path.join(repo, "gpui/crates/lattice-i18n/locales"), path.join(copy, "gpui/crates/lattice-i18n/locales"), { recursive: true });
    mkdirSync(path.join(copy, "src/locales/zh-CN"), { recursive: true });
    cpSync(path.join(repo, "src/locales/zh-CN/messages.po"), path.join(copy, "src/locales/zh-CN/messages.po"));
    const file = path.join(copy, "gpui/crates/lattice-i18n/locales/zh-CN/pdf.po");
    writeFileSync(file, `${readFileSync(file, "utf8")}\n\nmsgid "Aaa"\nmsgstr "啊"\n`);
    const run = spawnSync("node", [path.join(copy, "scripts/gpui-catalog.mjs"), "--check"], { encoding: "utf8" });
    expect(run.status).toBe(1);
    expect(run.stderr).toContain("pdf.po");
    const sort = spawnSync("node", [path.join(copy, "scripts/gpui-catalog.mjs"), "sort", "pdf"], { encoding: "utf8" });
    expect(sort.status).toBe(0);
    expect(spawnSync("node", [path.join(copy, "scripts/gpui-catalog.mjs"), "--check"]).status).toBe(0);
    expect(existsSync(file)).toBe(true);
  });
});
