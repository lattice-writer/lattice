/**
 * Export PDF exists so a Markdown file's images reach someone who has only
 * the file. The editor reads an image as it nears the viewport; the print
 * reads every image of the document at once, however far down it is, so the
 * PDF carries them all.
 */
import { cleanup, render, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { MarkdownPrintView } from "./print-view";

vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn(async () => undefined) }));

const PNG = "data:image/png;base64,cGxvdA==";

/** A viewport no block ever comes near: the editor would read none of the images. */
class FarIntersectionObserver {
  observe = () => undefined;
  unobserve = () => undefined;
  disconnect = () => undefined;
  takeRecords = () => [];
}

beforeEach(() => vi.stubGlobal("IntersectionObserver", FarIntersectionObserver));
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("reads every image of the document at once, for the PDF to carry them", async () => {
  const onLoadAsset = vi.fn<(path: string) => Promise<string | null>>(async () => PNG);
  render(
    <MarkdownPrintView
      text={"# Results\n\n![Plot](figures/plot.png)\n\nThe site, from above:\n\n![Site](../maps/site.png)\n"}
      activePath="notes/report.md"
      onLoadAsset={onLoadAsset}
      onDone={() => undefined}
    />,
  );

  await waitFor(() => expect(onLoadAsset.mock.calls.map(([path]) => path).sort())
    .toEqual(["maps/site.png", "notes/figures/plot.png"]));
  await waitFor(() => {
    const images = Array.from(document.querySelectorAll<HTMLImageElement>(".lx-md-print .lx-md-image img"));
    expect(images.map((image) => [image.alt, image.getAttribute("src")])).toEqual([["Plot", PNG], ["Site", PNG]]);
  });
});
