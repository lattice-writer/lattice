import { afterEach, describe, expect, it, vi } from "vitest";
import { openMarkdownLink } from "./markdown-link-routing";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
const openUrl = vi.hoisted(() => vi.fn<(url: string) => Promise<void>>(async () => undefined));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl }));
const notifyError = vi.hoisted(() => vi.fn());
vi.mock("../../telemetry/app-notify", () => ({ notifyError }));

afterEach(() => vi.clearAllMocks());

const ZOTERO = "zotero://open-pdf/library/items/PDF00001?page=3&annotation=ANNHIGH1";

describe("a link in a note", () => {
  it("to the web opens in the browser, and a refusal from the opener is shown", async () => {
    openMarkdownLink("notes/a.md", "https://arxiv.org/abs/2401.00001");
    expect(openUrl).toHaveBeenCalledWith("https://arxiv.org/abs/2401.00001");
    openUrl.mockRejectedValueOnce("not allowed by the opener scope");
    openMarkdownLink("notes/a.md", "https://arxiv.org/abs/2401.00002");
    await vi.waitFor(() => expect(notifyError).toHaveBeenCalledWith("Links", "Could not open the link", {
      detail: "not allowed by the opener scope",
    }));
  });

  it("into Zotero's PDF reader goes to the backend, which opens only that kind", async () => {
    invoke.mockResolvedValue(undefined);
    openMarkdownLink("notes/Lee2024Sparse.md", ZOTERO);
    await vi.waitFor(() => expect(invoke).toHaveBeenCalledWith("open_zotero_link", { url: ZOTERO }));
    expect(openUrl).not.toHaveBeenCalled();
    expect(notifyError).not.toHaveBeenCalled();
  });

  it("into Zotero says so when Zotero cannot be reached", async () => {
    invoke.mockRejectedValue("Lattice couldn't open Zotero: no application knows zotero://");
    openMarkdownLink("notes/Lee2024Sparse.md", ZOTERO);
    await vi.waitFor(() => expect(notifyError).toHaveBeenCalledWith("Papers", "Could not open Zotero", {
      detail: "Lattice couldn't open Zotero: no application knows zotero://",
    }));
  });

  it("to a paper's kept PDF, from the project root, opens that project file", () => {
    const onOpenProjectPath = vi.fn();
    openMarkdownLink("notes/deep/Lee2024Sparse.md", "/.research/papers/web-0123456789abcdef/original.pdf#page=3", onOpenProjectPath);
    expect(onOpenProjectPath).toHaveBeenCalledWith(".research/papers/web-0123456789abcdef/original.pdf");
  });

  it("to a heading's former fragment lands on that heading", () => {
    const page = document.createElement("div");
    page.innerHTML = `<h2 id="the-k-case" data-lx-former-id="the-case">The K case</h2>`;
    const scrolled = vi.fn();
    page.querySelector("h2")!.scrollIntoView = scrolled;
    for (const href of ["#the-k-case", "#the-case"]) openMarkdownLink("notes/a.md", href, undefined, page);
    expect(scrolled).toHaveBeenCalledTimes(2);
  });

  it("of any other zotero:// kind opens nothing", async () => {
    openMarkdownLink("notes/Lee2024Sparse.md", "zotero://select/library/items/PDF00001");
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(invoke).not.toHaveBeenCalled();
    expect(openUrl).not.toHaveBeenCalled();
  });
});
