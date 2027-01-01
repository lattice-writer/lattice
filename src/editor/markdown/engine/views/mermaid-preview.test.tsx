import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { MermaidDiagram } from "./mermaid-preview";

// jsdom draws no diagram; the pan-and-zoom library is the real one.
vi.mock("pele", () => ({ render: () => ({ svg: "<svg viewBox=\"0 0 100 100\" />" }) }));

afterEach(cleanup);

it("zooms the diagram with the installed pan-and-zoom library", async () => {
  render(<MermaidDiagram chart="graph LR; A-->B" />);
  const zoomIn = await screen.findByRole("button", { name: "Zoom in" });
  await waitFor(() => {
    fireEvent.click(zoomIn);
    expect(document.querySelector<HTMLElement>(".lx-md-mermaid-canvas")?.style.transform).toMatch(/scale\((?!1\))/);
  });
});
