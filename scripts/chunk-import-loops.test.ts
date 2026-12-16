// @vitest-environment node
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { build, type Rolldown } from "vite";
import { afterEach, describe, expect, it } from "vitest";
import { chunkImportLoops, chunkImportLoopsPlugin } from "./chunk-import-loops.ts";

// The shape v0.31.0 shipped: a named `editor` chunk holding a client whose
// own dependency (`marked`) only the lazy Python help reaches.
const FIXTURE: Record<string, string> = {
  "entry.js": 'export const load = [() => import("./languages.js"), () => import("./python-help.js")];\n',
  "vendor/editor/state.js": "export class Facet { static define() { return new Facet(); } }\n",
  "vendor/editor/lsp-client.js": [
    'import { Facet } from "./state.js";',
    'import { marked } from "../marked/marked.js";',
    "export const lspFacet = Facet.define();",
    "export const render = (text) => marked(text);",
  ].join("\n"),
  "vendor/marked/marked.js": "export const marked = (text) => `<p>${text}</p>`;\n",
  "languages.js": 'import { Facet } from "./vendor/editor/state.js";\nexport const language = Facet.define();\n',
  "python-help.js": [
    'import { Facet } from "./vendor/editor/state.js";',
    'import { render } from "./vendor/editor/lsp-client.js";',
    "export const help = Facet.define();",
    "export const hover = render;",
  ].join("\n"),
};

let scratch: string | null = null;
afterEach(() => {
  if (scratch) rmSync(scratch, { recursive: true, force: true });
  scratch = null;
});

/** Builds the fixture with `editor` named as vite.config.ts names its chunks; `inEditor` says which vendor files it takes. */
async function buildFixture(inEditor: (id: string) => boolean) {
  // Real path: module ids are resolved through symlinks, as macOS's temp folder is one.
  scratch = realpathSync(mkdtempSync(path.join(os.tmpdir(), "lattice-chunk-loops-")));
  for (const [file, code] of Object.entries(FIXTURE)) {
    mkdirSync(path.dirname(path.join(scratch, file)), { recursive: true });
    writeFileSync(path.join(scratch, file), code);
  }
  const output = await build({
    root: scratch,
    configFile: false,
    logLevel: "silent",
    plugins: [chunkImportLoopsPlugin()],
    build: {
      write: false,
      minify: false,
      rolldownOptions: {
        input: path.join(scratch, "entry.js"),
        // Rolldown refuses "strict" beside includeDependenciesRecursively: false.
        preserveEntrySignatures: "allow-extension",
        output: {
          codeSplitting: {
            groups: [{ name: (id: string) => (inEditor(id) ? "editor" : undefined), includeDependenciesRecursively: false }],
          },
        },
      },
    },
  }) as Rolldown.RolldownOutput;
  return output.output.filter((file): file is Rolldown.OutputChunk => file.type === "chunk");
}

describe("chunk import loops", () => {
  it("fails the build when a named chunk and a lazy chunk import each other, naming what each takes", async () => {
    const failure = buildFixture((id) => id.includes("/vendor/editor/"));
    await expect(failure).rejects.toThrow(/editor-[\w-]+\.js imports [\w/-]*python-help-[\w-]+\.js for vendor\/marked\/marked\.js/);
    await expect(failure).rejects.toThrow(/python-help-[\w-]+\.js imports [\w/-]*editor-[\w-]+\.js for vendor\/editor\/lsp-client\.js, vendor\/editor\/state\.js/);
  });

  it("builds once the client stays out of the named chunk", async () => {
    const chunks = await buildFixture((id) => id.includes("/vendor/editor/") && !id.includes("/vendor/editor/lsp-client"));
    const help = chunks.find((chunk) => chunk.name === "python-help")!;
    // Leaves out any helper module Rolldown adds of its own.
    const fixtureModules = help.moduleIds.filter((id) => id.startsWith(`${scratch}/`));
    expect(fixtureModules.map((id) => path.relative(scratch!, id)).sort()).toEqual(
      ["python-help.js", "vendor/editor/lsp-client.js", "vendor/marked/marked.js"],
    );
    expect(chunkImportLoops(new Map(chunks.map((chunk) => [chunk.fileName, chunk.imports])))).toEqual([]);
  });

  it("finds every loop, longer ones and a chunk importing itself, and only those", () => {
    const imports = new Map<string, string[]>([
      ["app.js", ["ui.js", "editor.js", "outside.js"]],
      ["ui.js", []],
      ["editor.js", ["parser.js", "ui.js"]],
      ["parser.js", ["help.js"]],
      ["help.js", ["editor.js", "ui.js"]],
      ["self.js", ["self.js"]],
    ]);
    expect(chunkImportLoops(imports)).toEqual([["editor.js", "help.js", "parser.js"], ["self.js"]]);
    expect(chunkImportLoops(new Map([["app.js", ["ui.js"]], ["ui.js", []]]))).toEqual([]);
  });
});
