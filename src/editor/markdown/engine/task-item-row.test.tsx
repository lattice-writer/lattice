/**
 * How the visual editor draws a task item that sits in a plain bulleted or
 * numbered list, which GFM allows (R-BLK-19): its box beside its text on one
 * row, where a plain item has its bullet, read through the editor's own
 * stylesheets over the editor's own DOM.
 */
import { readFileSync } from "node:fs";
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke }));

const STYLESHEETS = ["./lattice-visual-editor.css", "./lattice-visual-chrome.css"].map((name) => readFileSync(new URL(name, import.meta.url), "utf8"));

function renderEditor(text: string) {
  for (const css of STYLESHEETS) {
    const style = document.createElement("style");
    style.dataset.testSheet = "";
    style.textContent = css;
    document.head.append(style);
  }
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={vi.fn(() => true)} onUndo={() => true} onRedo={() => true} />);
}

/** The item whose own first paragraph reads `text`. */
const item = (text: string) => Array.from(screen.getByRole("textbox", { name: "Markdown document editor" }).querySelectorAll("li"))
  .find((li) => li.querySelector(":scope > div > p, :scope > p")?.textContent === text)!;

/** A rule's selectors, split at the commas outside `:is()` and `:not()`. */
function selectorList(text: string): string[] {
  const selectors: string[] = [];
  let depth = 0;
  let start = 0;
  [...text].forEach((char, index) => {
    if (char === "(") depth += 1;
    else if (char === ")") depth -= 1;
    else if (char === "," && depth === 0) {
      selectors.push(text.slice(start, index).trim());
      start = index + 1;
    }
  });
  return [...selectors, text.slice(start).trim()];
}

/** The rules that draw an `::after` on `element`, as a bullet does (jsdom computes no pseudo-element styles). */
const afterRules = (element: Element) => Array.from(document.styleSheets).flatMap((sheet) => Array.from(sheet.cssRules))
  .filter((rule): rule is CSSStyleRule => rule instanceof CSSStyleRule)
  .filter((rule) => selectorList(rule.selectorText).some((selector) => selector.endsWith("::after") && element.matches(selector.slice(0, -"::after".length))));

afterEach(() => {
  cleanup();
  document.head.querySelectorAll("style[data-test-sheet]").forEach((style) => style.remove());
});

describe("a task item in a plain list (R-BLK-19)", () => {
  it.each([
    ["bulleted", "- read the reviews\n- [ ] answer reviewer 2\n- after\n"],
    ["numbered", "1. read the reviews\n2. [ ] answer reviewer 2\n3. after\n"],
  ])("draws its box beside its text, with no bullet, in a %s list", (_kind, text) => {
    renderEditor(text);
    const task = item("answer reviewer 2");

    expect(Array.from(task.children).map((child) => child.tagName)).toEqual(["LABEL", "DIV"]);
    expect(getComputedStyle(task).display).toBe("flex");
    expect(getComputedStyle(task).listStyleType).toBe("none");
    expect(afterRules(task)).toEqual([]);
    expect(getComputedStyle(item("read the reviews")).display).not.toBe("flex");
  });

  it("leaves the bullet of the plain items beside it", () => {
    renderEditor("- read the reviews\n- [ ] answer reviewer 2\n");
    expect(afterRules(item("read the reviews"))).not.toEqual([]);
  });
});
