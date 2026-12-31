/**
 * Every place in the real editor that holds code or source opts out of the
 * system's double-space period (`typed-as-is.ts`); prose does not.
 */
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" });
const TEXT = ["Prose with `run()` and $x^2$ inline.", "```python\nrun()\n```", "<!-- note -->"].join("\n\n");

afterEach(cleanup);

describe("code and source are typed as is", () => {
  it("marks code blocks, inline code, raw source and the formula field, not prose", async () => {
    render(<LatticeVisualMarkdownEditor text={TEXT} activePath="notes.md" onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />);
    await waitFor(() => expect(surface().querySelector(".lx-md-code-pre")).not.toBeNull());
    await waitFor(() => expect(surface().querySelector(".lx-md-math .katex")).not.toBeNull());
    const glyph = surface().querySelector(".lx-md-math .katex")!;
    fireEvent.mouseDown(glyph, { button: 0 });
    fireEvent.mouseUp(glyph, { button: 0 });
    const holders = [
      surface().querySelector(".lx-md-code-pre"),
      surface().querySelector("p code"),
      surface().querySelector(".lx-md-raw-source"),
      await screen.findByRole("textbox", { name: "Formula" }),
    ];
    for (const holder of holders) {
      expect(holder).toHaveAttribute("writingsuggestions", "false");
      expect(holder).toHaveAttribute("spellcheck", "false");
    }
    expect(surface().querySelector("p")).not.toHaveAttribute("writingsuggestions");
  });
});
