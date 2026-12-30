import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { BibVisualEditor } from "./bib-visual-editor";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => []) }));

// The first entry is bibcite 0.6.16's answer for that address, the second CLIP's.
const source = `@misc{thinkingmachines2026taming,
  author = {{Thinking Machines}},
  title = {Taming Reward Seeking in Inkling 2 Small and Mini},
  url = {https://thinkingmachines.ai/blog/taming-reward-seeking/},
  year = {2026}
}

@inproceedings{radford2021learning,
  author = {Radford, Alec and Kim, Jong Wook},
  title = {Learning Transferable Visual Models From Natural Language Supervision},
  year = {2021}
}
`;

afterEach(cleanup);

// The intent: a brace-protected organisation author is read as one name.
describe("BibVisualEditor / sorting by author", () => {
  it("files an organisation under its own name, not under its last word", () => {
    render(
      <BibVisualEditor
        path="references.bib"
        source={source}
        projectRoot="/project"
        editable
        papers={[]}
        usageRevision={0}
        onChange={() => true}
        onUndo={() => false}
        onRedo={() => false}
        onOpenLine={vi.fn()}
        onOpenPaper={vi.fn()}
        onOpenUrl={vi.fn()}
        onResolveCitation={vi.fn()}
      />,
    );
    fireEvent.keyDown(screen.getByRole("button", { name: "Sort references: File order" }), { key: "Enter" });
    fireEvent.click(screen.getByRole("menuitemradio", { name: "Author" }));
    const [first, second] = screen.getAllByRole("option");
    expect(first.textContent).toContain("Learning Transferable Visual Models");
    expect(second.textContent).toContain("Taming Reward Seeking");
  });
});
