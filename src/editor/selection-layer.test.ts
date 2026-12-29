import { EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { selectedLines } from "./selection-layer";

// The ask: the selection's shape never paints past the end of a line.
describe("the lines of a selection", () => {
  it("stops before the spaces a selected line ends with, keeping its indentation", () => {
    const state = EditorState.create({ doc: "\\begin{x}   \n  body text  \n" });
    const lines = selectedLines(state, 2, state.doc.length);
    expect(lines.map((line) => state.sliceDoc(line.from, line.to))).toEqual(["egin{x}", "  body text", ""]);
  });

  it("keeps the spaces the range itself ends on", () => {
    const state = EditorState.create({ doc: "one two three" });
    expect(selectedLines(state, 0, 4)).toEqual([{ from: 0, to: 4 }]);
  });
});
