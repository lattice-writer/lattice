import { afterEach, describe, expect, it } from "vitest";
import { isRunnable, isRunnableKind, runCommandsStore, setRunCommand, storedRunCommand } from "./run-file";

afterEach(() => runCommandsStore.set({}));

// Intent: the classic Run button covers the same file kinds as the native app's `kind_of` (LATT-140).
describe("which files run", () => {
  it.each(["analyze.py", "scripts/build.sh", "a/b/Makefile", "plot.GP", "main.go", "run.R"])("%s is a code file", (path) => {
    expect(isRunnableKind(path)).toBe(true);
  });

  it.each(["main.tex", "notes.md", ".py", "data.csv", "makefile.txt"])("%s is not", (path) => {
    expect(isRunnableKind(path)).toBe(false);
  });

  it("builds a LaTeX or Typst file even when a command was chosen for it", () => {
    setRunCommand("/p", "main.tex", "echo hi");
    expect(isRunnable("/p", "main.tex")).toBe(false);
    expect(isRunnable("/p", "paper.typ")).toBe(false);
  });

  it("runs a file of another kind once its writer gives it a command, in that project only", () => {
    setRunCommand("/p", "data.csv", "head {file}");
    expect(isRunnable("/p", "data.csv")).toBe(true);
    expect(isRunnable("/q", "data.csv")).toBe(false);
  });

  it("goes back to the default command when the choice is cleared", () => {
    setRunCommand("/p", "a.py", " python3 {file} ");
    expect(storedRunCommand("/p", "a.py")).toBe("python3 {file}");
    setRunCommand("/p", "a.py", null);
    expect(storedRunCommand("/p", "a.py")).toBeNull();
    expect(runCommandsStore.get()["/p"] ?? {}).toEqual({});
  });
});
