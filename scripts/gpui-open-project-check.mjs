#!/usr/bin/env node
/**
 * `node scripts/gpui-open-project-check.mjs "<…/Lattice Beta.app>"`: the
 * release check of `open_project` on a real Mac, with the packaged app
 * (scripts/gpui-bundle.mjs) and calls made over SSH, which an in-app e2e
 * module cannot make: LaunchServices starts the app, so it runs with the
 * account's own HOME.
 *
 * Not covered: a Mac with nobody logged in, which a logged-in script cannot
 * reach.
 *
 * It needs Remote Login on, a key that lets `ssh localhost` in without a
 * prompt, a logged-in desktop, and Lattice Beta not running. It opens windows
 * and takes the front for the double-click case, so run it where nobody is
 * working. It puts Lattice Beta's settings and recent projects back as they
 * were and removes the projects it made under the home folder.
 */
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import assert from "node:assert/strict";

const bundle = path.resolve(process.argv[2] ?? "");
assert.equal(process.platform, "darwin", "this check runs on a Mac");
assert.ok(existsSync(path.join(bundle, "Contents", "Info.plist")), "name the Lattice Beta.app to check");
const plist = (key) =>
  execFileSync("plutil", ["-extract", key, "raw", path.join(bundle, "Contents", "Info.plist")], {
    encoding: "utf8",
  }).trim();
assert.equal(plist("CFBundleIdentifier"), "app.leo1oel.lattice-beta", "only Lattice Beta is checked");
const executable = path.join(bundle, "Contents", "MacOS", plist("CFBundleExecutable"));
const bridge = path.join(bundle, "Contents", "MacOS", "lattice-mcp-bridge");

const running = () =>
  execFileSync("/bin/ps", ["-x", "-o", "pid=,comm="], { encoding: "utf8" })
    .split("\n")
    .map((line) => line.trim().match(/^(\d+) (.*)$/))
    .filter((found) => found?.[2] === executable)
    .map((found) => Number(found[1]));
assert.deepEqual(running(), [], "quit Lattice Beta first");

const quoted = (text) => `'${text.replaceAll("'", `'\\''`)}'`;
const ssh = ["-o", "BatchMode=yes", "localhost"];
execFileSync("ssh", [...ssh, "true"], { stdio: "inherit" });

/** One tool call through the bridge, in an SSH session. */
function call(tool, args) {
  const command = [bridge, "call", tool, JSON.stringify(args)].map(quoted).join(" ");
  const started = Date.now();
  return new Promise((resolve) => {
    const child = spawn("ssh", [...ssh, command], { stdio: ["ignore", "pipe", "pipe"] });
    let out = "";
    let err = "";
    child.stdout.on("data", (data) => (out += data));
    child.stderr.on("data", (data) => (err += data));
    const overdue = setTimeout(() => child.kill(), 90_000);
    child.on("close", (status) => {
      clearTimeout(overdue);
      resolve({ status, out, err, seconds: (Date.now() - started) / 1000 });
    });
  });
}

/** The application in front, and every ordinary window on screen, front first. */
function screen() {
  const front = execFileSync("lsappinfo", ["front"], { encoding: "utf8" }).trim();
  const app = execFileSync("lsappinfo", ["info", "-only", "bundleID", front], { encoding: "utf8" })
    .match(/bundleID="([^"]*)"/)?.[1];
  const script = `ObjC.import('CoreGraphics');
    const all = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo(
      $.kCGWindowListOptionOnScreenOnly, $.kCGNullWindowID)));
    JSON.stringify(all.filter(w => w.kCGWindowLayer === 0)
      .map(w => ({ id: w.kCGWindowNumber, pid: w.kCGWindowOwnerPID })))`;
  const windows = JSON.parse(execFileSync("osascript", ["-l", "JavaScript", "-e", script], { encoding: "utf8" }));
  const pids = new Set(running());
  return { app, first: windows[0]?.id, lattice: windows.filter((window) => pids.has(window.pid)) };
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const settle = () => sleep(3000);

/** `open_project` while watching, for 6 s after the call starts and until it answers, that the app and window in front stay. */
async function watched(project, before) {
  let answered = false;
  const answer = call("open_project", { project }).finally(() => (answered = true));
  const started = Date.now();
  while (!answered || Date.now() - started < 6000) {
    const now = screen();
    assert.equal(now.app, before.app, "the app in front changed");
    assert.equal(now.first, before.first, "the front window changed");
    await sleep(250);
  }
  return answer;
}

/** Start Lattice Beta with no window, as a quiet launch does. */
async function startWithoutWindows() {
  execFileSync("open", ["-g", "-a", bundle, "--args", "--quiet-launch"]);
  await settle();
  assert.equal(running().length, 1);
  assert.equal(screen().lattice.length, 0, "a quiet launch opened a window");
}

async function quit() {
  for (const pid of running()) process.kill(pid);
  while (running().length) await settle();
}

const data = path.join(os.homedir(), "Library", "Application Support", "lattice-gpui");
mkdirSync(data, { recursive: true });
const kept = ["settings.json", "recent-projects.json", "pdf.json", "window-state.json"].map((name) => {
  const file = path.join(data, name);
  return [file, existsSync(file) ? readFileSync(file) : null];
});
const work = mkdtempSync(path.join(os.homedir(), "lattice-open-check-"));
const projects = ["Alpha Paper", "beta-paper", "Gamma"].map((name) => {
  const folder = path.join(work, name);
  mkdirSync(folder);
  writeFileSync(path.join(folder, "main.tex"), "\\documentclass{article}\\begin{document}x\\end{document}\n");
  return { name, path: folder, openedAt: Date.now() };
});
const [alpha, beta, gamma] = projects;
const settings = kept[0][1] ? JSON.parse(kept[0][1]) : {};
const switched = (mcpHost) =>
  writeFileSync(path.join(data, "settings.json"), JSON.stringify({ ...settings, mcpHost }));

const ok = (answer) => {
  assert.equal(answer.status, 0, answer.err);
  return JSON.parse(answer.out);
};
const passed = (name) => console.log(`pass: ${name}`);

try {
  writeFileSync(path.join(data, "recent-projects.json"), JSON.stringify(projects));

  switched(false);
  const off = await call("open_project", { project: alpha.name });
  assert.equal(off.status, 1, off.out);
  assert.match(off.err, /Settings › Agent › MCP/);
  assert.deepEqual(running(), []);
  passed("the switch off: nothing started, the answer says where to turn it on");

  switched(true);
  const before = screen();
  const cold = await watched("alpha-paper", before);
  assert.equal(ok(cold).folder, alpha.path);
  assert.ok(cold.seconds <= 15, `took ${cold.seconds}s`);
  await settle();
  let now = screen();
  assert.equal(now.app, before.app, "the app in front changed");
  assert.equal(now.first, before.first, "the front window changed");
  assert.equal(now.lattice.length, 1);
  const read = await call("read_file", { path: "main.tex", project: alpha.path });
  assert.equal(read.status, 0, read.err);
  passed(`a cold start over SSH behind the front app, ${cold.seconds}s`);

  const again = await call("open_project", { project: alpha.path });
  assert.equal(ok(again).alreadyOpen, true);
  await settle();
  assert.deepEqual(screen(), now);
  passed("a project already open: answered, the screen unchanged");

  // What a click on the Dock icon sends.
  execFileSync("open", ["-a", bundle]);
  await settle();
  now = screen();
  assert.equal(now.app, "app.leo1oel.lattice-beta", "`open -a` did not bring Lattice to the front");
  ok(await watched("Beta Paper", now));
  await settle();
  let after = screen();
  assert.equal(after.first, now.first, "the new window covered the current one");
  assert.equal(after.lattice.length, now.lattice.length + 1);
  passed("Lattice in front: the new window opens behind the current one");

  await quit();
  const both = await Promise.all([
    call("open_project", { project: gamma.name }),
    call("open_project", { project: gamma.path }),
  ]);
  both.forEach(ok);
  await settle();
  assert.equal(running().length, 1);
  assert.equal(screen().lattice.length, 1);
  passed("two calls at once: one app, one window, both answered");

  await quit();
  await startWithoutWindows();
  const desktop = screen();
  ok(await watched(alpha.name, desktop));
  assert.equal(screen().lattice.length, 1);
  passed("running with no window: a window behind the front app");

  // The project's PDF was left in a window of its own.
  await quit();
  writeFileSync(path.join(data, "pdf.json"), JSON.stringify({ windows: { [beta.path]: { open: true } } }));
  execFileSync("open", ["-a", bundle]);
  await settle();
  ok(await call("open_project", { project: alpha.name }));
  execFileSync("open", ["-a", bundle]);
  await settle();
  now = screen();
  ok(await watched(beta.name, now));
  await settle();
  assert.equal(screen().first, now.first, "the restored PDF window took the front");
  assert.equal(screen().lattice.length, now.lattice.length + 2);
  passed("a PDF in its own window: it and the workspace stay behind");

  // The last window was left in full screen.
  await quit();
  writeFileSync(
    path.join(data, "window-state.json"),
    JSON.stringify({ x: 100, y: 100, width: 1200, height: 800, fullscreen: true }),
  );
  const plain = screen();
  ok(await watched(gamma.name, plain));
  passed("last left in full screen: the screen is not switched");

  await quit();
  execFileSync("open", ["-a", bundle, path.join(beta.path, "main.tex")]);
  await settle();
  await settle();
  after = screen();
  assert.equal(after.app, "app.leo1oel.lattice-beta");
  passed("opening a .tex file still brings Lattice to the front");
} finally {
  await quit();
  for (const [file, contents] of kept) {
    if (contents) writeFileSync(file, contents);
    else rmSync(file, { force: true });
  }
  rmSync(work, { recursive: true, force: true });
}
