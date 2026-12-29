import { act, cleanup, render, waitFor } from "@testing-library/react";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

afterEach(cleanup);

const PAPER = String.raw`The forward process admits sampling $x_t$ at an arbitrary timestep:

<a id="S2.E4"></a>

$$
q(x_t|x_0) = \mathcal{N}(x_t; \sqrt{\bar\alpha_t}x_0, (1-\bar\alpha_t)I)
$$

Efficient training is therefore possible.
`;

describe("copying from a paper's full text", () => {
  // Intent: copying a paragraph with its equation does not add the converter's anchor lines.
  it("copies the paragraphs and equations without the anchor lines", async () => {
    render(
      <LatticeVisualMarkdownEditor text={PAPER} activePath=".research/papers/2006.11239/paper.md" optimizeForReading onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />,
    );
    await waitFor(() => expect(document.getElementById("S2.E4")).not.toBeNull());
    const { editor } = document.querySelector<HTMLElement & { editor: Editor }>(".lx-md-surface")!;
    act(() => void editor.commands.selectAll());
    const copied = editor.view.serializeForClipboard(editor.state.selection.content()).text;
    expect(copied).not.toContain("<a id");
    expect(copied).toMatch(/timestep:\n\n[^\n]/);
    expect(copied).toContain(String.raw`\sqrt{\bar\alpha_t}x_0`);
    expect(copied).toContain("Efficient training is therefore possible.");
  });
});
