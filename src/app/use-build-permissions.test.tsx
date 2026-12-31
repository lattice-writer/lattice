/**
 * The review's rules for what a build may ask: an Allow builds the document
 * that asked again, only in the project it was drawn for, a closed question is not asked again, and
 * other messages offer no Allow.
 */
import { invoke } from "@tauri-apps/api/core";
import { act, cleanup, render, renderHook, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { ProjectSnapshot } from "../app-types";
import type { CompileDiagnostic } from "../build/compile-diagnostics";
import { AllowAction } from "../build/compile-diagnostics-panel";
import { dismissAppToast, dismissAppToastByDedupeKey, getAppLogEntry, getAppToastOptions, getVisibleAppToastIds } from "../telemetry/app-log-store";
import { LATEXMKRC_QUESTION, useBuildPermissions } from "./use-build-permissions";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const project = (root: string) =>
  ({ root, manifest: { projectId: `id of ${root}`, name: "Attention" } }) as ProjectSnapshot;

const needsShellEscape: CompileDiagnostic = {
  file: "main.tex", line: 4, level: "error",
  message: "Package minted Error: You must invoke LaTeX with the -shell-escape flag.",
  params: { shellEscape: "true" },
};
const leftOut = (ask: "true" | "false"): CompileDiagnostic => ({
  level: ask === "true" ? "warning" : "info",
  message: "The project's latexmkrc did not run, because it can run any program on this computer.",
  code: "latexmkrc-not-run", params: { file: "latexmkrc", version: "9b1c", ask },
});

function open(diagnostics: CompileDiagnostic[]) {
  const runBuild = vi.fn(async () => {});
  const setProject = vi.fn();
  const build = (items: CompileDiagnostic[]) =>
    ({ diagnostics: items, rootDocument: "supplement.tex" }) as Parameters<typeof useBuildPermissions>[2]["build"];
  const hook = renderHook(
    (props: { root: string; build: ReturnType<typeof build> }) =>
      useBuildPermissions(project(props.root), setProject, { build: props.build, runBuild }),
    { initialProps: { root: "/papers/attention", build: build(diagnostics) } },
  );
  return { ...hook, runBuild, setProject, build };
}

const question = () => getVisibleAppToastIds()
  .filter((id) => getAppLogEntry(id)?.title === "Attention’s latexmkrc was not run")
  .map((id) => ({ id, options: getAppToastOptions(id) }))[0];

const calls = (command: string) => vi.mocked(invoke).mock.calls.filter(([name]) => name === command);

beforeEach(() => {
  vi.mocked(invoke).mockReset().mockResolvedValue({});
});
afterEach(() => {
  cleanup();
  dismissAppToastByDedupeKey(LATEXMKRC_QUESTION);
});

// The one whose build asked, whatever is in front when the answer comes.
const asked = { projectRoot: "/papers/attention", path: "supplement.tex" };

it("allows shell escape for the project on screen and builds it again", async () => {
  const { result, runBuild } = open([needsShellEscape]);
  act(() => result.current(needsShellEscape));
  await waitFor(() => expect(runBuild).toHaveBeenCalledWith(true, { requested: true, sound: true, document: asked }));
  expect(calls("answer_shell_escape")).toEqual([
    ["answer_shell_escape", { projectRoot: "/papers/attention", projectId: "id of /papers/attention", allow: true }],
  ]);
});

it("builds nothing when the window moved to another project before the answer was saved", async () => {
  let saved = (_: unknown) => {};
  vi.mocked(invoke).mockImplementation(() => new Promise((resolve) => { saved = resolve; }));
  const { result, rerender, runBuild, setProject, build } = open([needsShellEscape]);
  act(() => result.current(needsShellEscape));
  await waitFor(() => expect(calls("answer_shell_escape")).toHaveLength(1));
  rerender({ root: "/papers/other", build: build([]) });
  await act(async () => saved({}));
  expect(runBuild).not.toHaveBeenCalled();
  expect(setProject).not.toHaveBeenCalled();
});

it("allows the latexmkrc bytes it asked about and builds again", async () => {
  const { runBuild } = open([leftOut("true")]);
  await waitFor(() => expect(question()).toBeDefined());
  act(() => question()?.options?.secondaryAction?.onClick());
  await waitFor(() => expect(runBuild).toHaveBeenCalledWith(true, { requested: true, sound: false, document: asked }));
  expect(calls("answer_latexmkrc")).toEqual([["answer_latexmkrc", {
    projectRoot: "/papers/attention", projectId: "id of /papers/attention", version: "9b1c", allow: true,
  }]]);
});

it("keeps it off when the question is closed, and does not ask again", async () => {
  const { rerender, runBuild, build } = open([leftOut("true")]);
  await waitFor(() => expect(question()).toBeDefined());
  act(() => dismissAppToast(question()?.id ?? ""));
  await waitFor(() => expect(calls("answer_latexmkrc")).toHaveLength(1));
  expect(calls("answer_latexmkrc")[0][1]).toMatchObject({ allow: false });
  // What the next build says of an answered file.
  rerender({ root: "/papers/attention", build: build([leftOut("false")]) });
  await act(async () => {});
  expect(question()).toBeUndefined();
  expect(runBuild).not.toHaveBeenCalled();
});

it("offers no Allow beside a message that asks for none", () => {
  const unrelated: CompileDiagnostic = { file: "main.tex", line: 9, level: "warning", message: "Overfull \\hbox" };
  const { rerender } = render(<AllowAction diagnostic={unrelated} onAllow={() => {}} />);
  expect(screen.queryByRole("button")).toBeNull();
  rerender(<AllowAction diagnostic={needsShellEscape} onAllow={() => {}} />);
  expect(screen.getByRole("button", { name: "Allow shell escape on this computer" })).toBeInTheDocument();
  expect(screen.getByText("With shell escape on, TeX can run any program on this computer.")).toBeInTheDocument();
});
