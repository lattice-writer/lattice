import { describe, expect, it, vi } from "vitest";
import { restore, serializeAsJSON } from "@excalidraw/excalidraw";

// The other half of gpui/crates/lattice-board-core/tests/lattice_interop.rs:
// Excalidraw reads what the Mac app's board core writes, and writes what that
// core reads back.

vi.hoisted(() => {
  Object.defineProperty(HTMLCanvasElement.prototype, "getContext", {
    configurable: true, writable: true, value: () => ({ filter: "none" }),
  });
});

const files = import.meta.glob("../../../gpui/crates/lattice-board-core/tests/fixtures/interop/*.excalidraw", {
  query: "?raw", import: "default", eager: true,
}) as Record<string, string>;
const dir = "../../../gpui/crates/lattice-board-core/tests/fixtures/interop";

type Json = Record<string, unknown> & { id: string; type: string; isDeleted?: boolean };

describe.each(["all-elements", "excalidraw-com", "tutorial"])("Excalidraw and the board core: %s", (name) => {
  it("keeps every element, picture and unknown field", () => {
    const written = JSON.parse(files[`${dir}/${name}.lattice.excalidraw`]);
    // Excalidraw 0.18.1 has no sticky notes and drops them
    const expected = (written.elements as Json[]).filter((e) => e.type !== "stickynote" && !e.isDeleted);
    const scene = restore(written, null, null);
    const restored = new Map(scene.elements.map((e) => [e.id, e as unknown as Json]));
    for (const element of expected) {
      const kept = restored.get(element.id)!;
      expect(kept, element.id).toBeDefined();
      for (const key of ["type", "x", "y", "angle", "fileId", "text", "customData", "customFlag"]) {
        // Excalidraw moves a line's origin to its first point
        if ((key === "x" || key === "y") && "points" in element) continue;
        if (element[key] !== undefined) expect(kept[key], `${element.id} ${key}`).toEqual(element[key]);
      }
    }
    expect(scene.files).toEqual(written.files ?? {});

    const theirs = serializeAsJSON(scene.elements, scene.appState, scene.files, "local");
    const committed = files[`${dir}/${name}.excalidraw-com.excalidraw`];
    const same = committed !== undefined && JSON.stringify(JSON.parse(committed)) === JSON.stringify(JSON.parse(theirs));
    if (!same) console.log(`BEGIN ${name}.excalidraw-com.excalidraw\n${theirs}\nEND ${name}.excalidraw-com.excalidraw`);
    expect(same, "Excalidraw writes something else than the committed file").toBe(true);
  });
});
