import { dirNode, dropFinderPaths, expectInvoked, fileNode, findElement, findProjectTreeItem, projectSnapshot, refreshableProject, ROOT, setInterfaceLanguage, stubElementFromPoint } from "./app-test-utils";
import { appHarness } from "./app-test-mount";
import { open } from "@tauri-apps/plugin-dialog";
import { fireEvent, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { getAppLogEntries } from "../telemetry/app-log-store";

const { renderApp } = appHarness();

/** The detail of the log entry that records `action` starting, without its trace tag. */
const startedWith = (action: string) => getAppLogEntries().find((entry) => entry.title === `▶ ${action}`)?.detail.split("\n")[0];

describe("import activity log", () => {
  it("lists the imported files with Chinese's enumeration comma", async () => {
    await setInterfaceLanguage("zh-CN");
    vi.mocked(open).mockResolvedValue(["/tmp/a.png", "/tmp/b.png"]);
    renderApp({
      ...refreshableProject(projectSnapshot({ files: [dirNode("figures"), fileNode("main.tex")] })),
      import_project_files: () => ({ conflicts: [], files: [], entries: [], skipped: [] }),
      import_project_assets: () => [],
    });

    await findProjectTreeItem("main.tex");
    stubElementFromPoint(await findElement(".project-section"));
    await dropFinderPaths(["/tmp/notes.md", "/tmp/data.csv"]);
    await expectInvoked("import_project_files", { paths: ["/tmp/notes.md", "/tmp/data.csv"], targetDirectory: "", projectRoot: ROOT });
    expect(startedWith("导入文件")).toBe("/tmp/notes.md、/tmp/data.csv");

    fireEvent.contextMenu(await findProjectTreeItem("figures/"));
    fireEvent.click(await screen.findByRole("menuitem", { name: "导入图片" }));
    await expectInvoked("import_project_assets", { paths: ["/tmp/a.png", "/tmp/b.png"], targetDirectory: "figures", projectRoot: ROOT });
    expect(startedWith("导入图表")).toBe("/tmp/a.png、/tmp/b.png");
  });
});
