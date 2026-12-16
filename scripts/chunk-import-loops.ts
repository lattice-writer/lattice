import path from "node:path";
import type { Plugin } from "vite";

/**
 * Fails the app's build when its chunks import each other, directly or
 * through other chunks.
 *
 * vite.config.ts gathers a few packages into named chunks (`editor`,
 * `parser`, `ui`, ...) without their dependencies
 * (`includeDependenciesRecursively: false`), so that startup is not one large
 * chunk. A dependency it does not name goes wherever Rolldown's automatic
 * split puts it, and one that only a lazy module reaches lands in that lazy
 * module's chunk. When a named chunk holds a package whose own dependency
 * landed there, the two chunks import each other, so one of them runs before
 * the other has finished: its top level reads the other's exports while they
 * are still undefined, and the whole window fails to render. Only running the
 * built app shows it, and the built Windows and Linux app first runs in the
 * installer and AppImage checks, after a release: v0.31.0's `editor` chunk
 * held `@codemirror/lsp-client`, the Python help's lazy chunk held the
 * `marked` it imports, and both stopped at "Lattice couldn't open this window".
 *
 * Dynamic `import()` is not a loop: it runs after its importer has finished.
 */

/** Each chunk's static imports, by file name. */
type ChunkImports = ReadonlyMap<string, readonly string[]>;

/**
 * Every set of chunks that import one another through static imports (the
 * graph's strongly connected components with more than one chunk, or a chunk
 * that imports itself), each sorted by file name.
 */
export function chunkImportLoops(imports: ChunkImports): string[][] {
  // Tarjan's algorithm, iterative so a long import chain cannot exhaust the stack.
  const order = new Map<string, number>();
  const low = new Map<string, number>();
  const onStack = new Set<string>();
  const stack: string[] = [];
  const loops: string[][] = [];
  for (const root of imports.keys()) {
    if (order.has(root)) continue;
    const frames: { chunk: string; next: number }[] = [{ chunk: root, next: 0 }];
    order.set(root, order.size);
    low.set(root, order.get(root)!);
    stack.push(root);
    onStack.add(root);
    while (frames.length) {
      const frame = frames[frames.length - 1];
      const targets = imports.get(frame.chunk) ?? [];
      if (frame.next < targets.length) {
        const target = targets[frame.next++];
        if (!imports.has(target)) continue;
        if (!order.has(target)) {
          order.set(target, order.size);
          low.set(target, order.get(target)!);
          stack.push(target);
          onStack.add(target);
          frames.push({ chunk: target, next: 0 });
        } else if (onStack.has(target)) {
          low.set(frame.chunk, Math.min(low.get(frame.chunk)!, order.get(target)!));
        }
        continue;
      }
      frames.pop();
      if (frames.length) {
        const parent = frames[frames.length - 1].chunk;
        low.set(parent, Math.min(low.get(parent)!, low.get(frame.chunk)!));
      }
      if (low.get(frame.chunk) !== order.get(frame.chunk)) continue;
      const component: string[] = [];
      let member: string;
      do {
        member = stack.pop()!;
        onStack.delete(member);
        component.push(member);
      } while (member !== frame.chunk);
      if (component.length > 1 || targets.includes(frame.chunk)) loops.push(component.sort());
    }
  }
  return loops.sort((a, b) => a[0].localeCompare(b[0]));
}

/** A module's package (`@codemirror/view`, `marked`), or its path in the project. */
function moduleLabel(id: string, root: string): string {
  const inPackage = id.lastIndexOf("/node_modules/");
  if (inPackage < 0) return path.relative(root, id.replace(/\?.*$/, "")).split(path.sep).join("/");
  const [scope, name] = id.slice(inPackage + "/node_modules/".length).split("/");
  return scope.startsWith("@") ? `${scope}/${name}` : scope;
}

const MAX_NAMED_MODULES = 6;

export function chunkImportLoopsPlugin(): Plugin {
  let root = process.cwd();
  return {
    name: "lattice:chunk-import-loops",
    apply: "build",
    configResolved(config) {
      root = config.root;
    },
    generateBundle(_options, bundle) {
      const chunks = Object.values(bundle).flatMap((output) => (output.type === "chunk" ? [output] : []));
      const loops = chunkImportLoops(new Map(chunks.map((chunk) => [chunk.fileName, chunk.imports])));
      if (!loops.length) return;
      const chunkOfModule = new Map<string, string>();
      for (const chunk of chunks) for (const id of chunk.moduleIds) chunkOfModule.set(id, chunk.fileName);
      const byName = new Map(chunks.map((chunk) => [chunk.fileName, chunk]));
      const lines: string[] = [];
      for (const loop of loops) {
        for (const importer of loop) {
          for (const imported of byName.get(importer)!.imports.filter((name) => loop.includes(name))) {
            // The modules the importer takes from the imported chunk: what moving one of them would break.
            const used = new Set<string>();
            for (const id of byName.get(importer)!.moduleIds) {
              for (const dependency of this.getModuleInfo(id)?.importedIds ?? []) {
                if (chunkOfModule.get(dependency) === imported) used.add(moduleLabel(dependency, root));
              }
            }
            const names = [...used].sort();
            const shown = names.slice(0, MAX_NAMED_MODULES).join(", ");
            const more = names.length > MAX_NAMED_MODULES ? ` and ${names.length - MAX_NAMED_MODULES} more` : "";
            lines.push(`  ${importer} imports ${imported}${names.length ? ` for ${shown}${more}` : ""}`);
          }
        }
      }
      this.error([
        "The built chunks import each other, so one runs before the other has finished and the app fails to render:",
        ...lines,
        "Leave the package that pulls in the lazy chunk out of its named chunk in vite.config.ts (manualChunkName),",
        "as @codemirror/lsp-client is; see docs/architecture.md, \"No import loops between chunks\".",
      ].join("\n"));
    },
  };
}
