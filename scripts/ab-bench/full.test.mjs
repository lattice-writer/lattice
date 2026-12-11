// Intent: the full mode drives each step with keys both releases share (Cmd-P Quick Open, Cmd-K
// command palette, Cmd-S build), times a keyed step from its last key rather than from osascript's
// start, lets a step take a different action in each app, and stops after the warm-up round when a
// step measured nothing. Expected values below are typed by hand.
import { assert, test } from "vitest";
import { DEFAULT_STEPS, forApp, keyScript, unmeasuredSteps } from "./full.mjs";

test("a keyed step brings the app to the front, then reads the clock right before its last key", () => {
  const lines = keyScript(4242, ["cmd-p", "pause", "type:large.md", "return"]);
  assert.deepStrictEqual(lines.slice(lines.indexOf('tell application "System Events"')), [
    'tell application "System Events"',
    "set target to first process whose unix id is 4242",
    "if frontmost of target is false then",
    "set frontmost of target to true",
    "delay 0.5",
    "end if",
    'keystroke "p" using {command down}',
    "delay 0.8",
    'keystroke "large.md"',
    "set pressedAt to my wallClock()",
    "key code 36",
    "end tell",
    "return pressedAt",
  ]);
});

test("chords take every modifier, and typed text keeps its quotes and backslashes", () => {
  const lines = keyScript(7, ["cmd-shift-p", 'type:see "Notes" \\ draft']);
  assert.include(lines, 'keystroke "p" using {command down, shift down}');
  assert.include(lines, 'keystroke "see \\"Notes\\" \\\\ draft"');
});

test("an unknown key or modifier stops the run instead of pressing something else", () => {
  assert.throws(() => keyScript(7, ["hyper-p"]), /unknown modifier "hyper"/);
  assert.throws(() => keyScript(7, ["cmd-f13"]), /unknown key "f13"/);
});

test("a step can act differently in each app, and an app given null skips it", () => {
  const visual = { A: { keys: ["cmd-k", "pause", "type:Preview Markdown"] }, B: null };
  assert.deepStrictEqual(forApp(visual, "A"), { keys: ["cmd-k", "pause", "type:Preview Markdown"] });
  assert.strictEqual(forApp(visual, "B"), null);
  assert.deepStrictEqual(forApp({ keys: ["return"] }, "B"), { keys: ["return"] });
  assert.deepStrictEqual(forApp(["touch", "{project}/main.tex"], "A"), ["touch", "{project}/main.tex"]);
});

test("the warm-up names each step that ran but measured nothing the table reads", () => {
  const steps = [...DEFAULT_STEPS, { id: "classicOnly", kind: "visual", trigger: { A: { keys: ["return"] }, B: null }, waitSeconds: 5 }];
  // A session's `measured` as the native app's warm-up could leave it: Visual never settled inside its window, the build
  // wrote no PDF, and big.pdf's end screenshot showed the page where the recording ended on a placeholder.
  const measured = {
    launch: { firstChangeMs: 412.5, settledMs: 2890.1 },
    markdownSource: { firstChangeMs: 95.2, settledMs: 640.8 },
    markdownVisual: { firstChangeMs: 120.4, settledMs: null },
    bigPdf: { firstChangeMs: 88.1, settledMs: null, endScreenDiffers: true },
    compile: null,
    classicOnly: null,
  };
  assert.deepStrictEqual(unmeasuredSteps(steps, measured, "B"), ["compile", "markdownVisual"]);
  assert.deepStrictEqual(unmeasuredSteps(steps, measured, "A"), ["compile", "markdownVisual", "classicOnly"]);
});
