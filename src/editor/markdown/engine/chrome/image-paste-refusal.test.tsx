/**
 * An image pasted into a visual page that takes no edits is refused to the
 * host, which says why, and nothing is imported into the project.
 */
import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { VisualMarkdownEditorProps } from "../../visual-editor-props";
import { LatticeVisualMarkdownEditor } from "../lattice-visual-editor";

vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke: vi.fn() }));

afterEach(cleanup);

/** Paste an image into the page rendered with `props`. */
async function pasteImage(props: Partial<VisualMarkdownEditorProps>) {
  const onImportAsset = vi.fn(async () => "figures/a.png");
  render(<LatticeVisualMarkdownEditor text="Words" activePath="notes.md" onImportAsset={onImportAsset} onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} {...props} />);
  // A draft locks the page in a microtask after it renders.
  await act(async () => {});
  const event = new Event("paste", { bubbles: true, cancelable: true });
  const files = [new File(["image"], "a.png", { type: "image/png" })];
  Object.defineProperty(event, "clipboardData", { value: { files, items: [{ type: "image/png" }], types: ["Files"], getData: () => "" } });
  act(() => void screen.getByRole("textbox", { name: "Markdown document editor" }).dispatchEvent(event));
  return onImportAsset;
}

describe("an image pasted into a page that takes no edits", () => {
  it("is refused during a draft", async () => {
    const onRefused = vi.fn();
    const onImportAsset = await pasteImage({ draft: { at: 5, onRefused } });
    expect(onRefused).toHaveBeenCalledWith("image");
    expect(onImportAsset).not.toHaveBeenCalled();
  });

  it("is refused on a read-only page", async () => {
    const onImagePasteRefused = vi.fn();
    const onImportAsset = await pasteImage({ editable: false, onImagePasteRefused });
    expect(onImagePasteRefused).toHaveBeenCalledTimes(1);
    expect(onImportAsset).not.toHaveBeenCalled();
  });
});
