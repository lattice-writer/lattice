/**
 * Export PDF exists so a Markdown file's images reach someone who has only
 * the file: the print is saved once its images have drawn, and once the wait
 * runs out it goes ahead with what has drawn. The native app's host gives the
 * page 40 s to answer, counting on this 20 s wait
 * (`gpui/crates/lattice-gpui/src/editor_panel/export_pdf.rs`).
 */
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { watchDrawn } from "./print-drawn";

beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  vi.useRealTimers();
  document.body.replaceChildren();
});

function print(html: string): HTMLElement {
  const root = document.createElement("div");
  root.innerHTML = html;
  document.body.append(root);
  return root;
}

it("waits while an image is still loading, then says the print has drawn", async () => {
  const root = print('<h1>Results</h1><span class="lx-md-image-loading"></span>');
  const done = vi.fn();
  watchDrawn(root, done);

  await vi.advanceTimersByTimeAsync(5_000);
  expect(done).not.toHaveBeenCalled();

  const image = document.createElement("img");
  image.className = "is-loaded";
  root.querySelector(".lx-md-image-loading")!.replaceWith(image);
  await vi.advanceTimersByTimeAsync(1_000);
  expect(done).toHaveBeenCalledExactlyOnceWith(true);
});

it("prints what has drawn once an image has kept it waiting 20 seconds", async () => {
  const root = print('<span class="lx-md-image-loading"></span>');
  const done = vi.fn();
  watchDrawn(root, done);

  await vi.advanceTimersByTimeAsync(19_900);
  expect(done).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(100);
  expect(done).toHaveBeenCalledExactlyOnceWith(false);
});

it("waits for a project picture an HTML block is still reading into its shadow root", async () => {
  const root = print('<div class="lx-md-html-surface"></div>');
  const shadow = root.querySelector(".lx-md-html-surface")!.attachShadow({ mode: "open" });
  shadow.innerHTML = '<img data-loading="">';
  const done = vi.fn();
  watchDrawn(root, done);

  await vi.advanceTimersByTimeAsync(5_000);
  expect(done).not.toHaveBeenCalled();

  shadow.querySelector("img")!.removeAttribute("data-loading");
  await vi.advanceTimersByTimeAsync(1_000);
  expect(done).toHaveBeenCalledExactlyOnceWith(true);
});
