#!/usr/bin/env node
/**
 * `node scripts/readme-shots.mjs` — reshoot the 7 README screenshots in
 * `docs/images/` from the native Mac GPUI app in English (`--scenario readme-shots`).
 *
 * Uses a scratch copy of `src-tauri/templates/tutorial` (with `main.pdf` compiled
 * once), a scratch `HOME` and `LATTICE_GPUI_STATE_DIR` so the user's own Lattice
 * data is never touched, and encodes each PNG to WebP with `cwebp`.
 *
 * Options:
 *   --only <list>   Comma-separated subset of shots (hero-light,hero-dark,review,papers,collab,formats,history)
 *   --out <dir>     Output directory for WebP files (default: docs/images)
 *   --app <path>    Path to lattice-gpui binary (default: gpui/target/release/lattice-gpui)
 *   --pdf <path>    Reuse a pre-built main.pdf instead of running latexmk
 *   --keep-scratch  Keep the scratch folder after exit for debugging
 */
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { TUTORIAL_TEMPLATE } from "../design-system/screens/tutorial.mjs";

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const NEURIPS_STYLE = join(REPO, "src-tauri/templates/neurips-2026/neurips_2026.sty");
const DEFAULT_APP = join(REPO, "gpui/target/release/lattice-gpui");
const DEFAULT_OUT = join(REPO, "docs/images");

const SHOTS = [
  { name: "hero-light", theme: "light" },
  { name: "hero-dark", theme: "dark" },
  { name: "review", theme: "light" },
  { name: "papers", theme: "light" },
  { name: "collab", theme: "light" },
  { name: "formats", theme: "light" },
  { name: "history", theme: "light" },
];

function parseArgs(argv) {
  const opts = { only: null, out: DEFAULT_OUT, app: DEFAULT_APP, pdf: null, keepScratch: false };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--only") opts.only = new Set(argv[++i].split(",").map((s) => s.trim()).filter(Boolean));
    else if (arg === "--out") opts.out = resolve(argv[++i]);
    else if (arg === "--app") opts.app = resolve(argv[++i]);
    else if (arg === "--pdf") opts.pdf = resolve(argv[++i]);
    else if (arg === "--keep-scratch") opts.keepScratch = true;
    else throw new Error(`Unknown argument: ${arg}`);
  }
  return opts;
}

function run(cmd, args, options = {}) {
  const res = spawnSync(cmd, args, { encoding: "utf8", ...options });
  if (res.error) throw new Error(`${cmd} failed to start: ${res.error.message}`);
  if (res.status !== 0) {
    throw new Error(`${cmd} ${args.join(" ")} exited ${res.status}:\n${(res.stderr || res.stdout || "").slice(-2000)}`);
  }
  return res;
}

function buildTutorialPdf(scratchRoot) {
  const buildDir = join(scratchRoot, "pdf-build");
  cpSync(TUTORIAL_TEMPLATE, buildDir, { recursive: true });
  // The tutorial loads `neurips`, which the app supplies from its NeurIPS template.
  cpSync(NEURIPS_STYLE, join(buildDir, "neurips.sty"));
  const env = { ...process.env, PATH: `/Library/TeX/texbin:${process.env.PATH ?? ""}` };
  run("latexmk", ["-pdf", "-interaction=nonstopmode", "-halt-on-error", "main.tex"], { cwd: buildDir, env });
  const pdf = join(buildDir, "main.pdf");
  if (!existsSync(pdf)) throw new Error("latexmk did not produce main.pdf");
  return pdf;
}

function stageBaseProject(dir, pdfPath) {
  rmSync(dir, { recursive: true, force: true });
  cpSync(TUTORIAL_TEMPLATE, dir, { recursive: true });
  cpSync(pdfPath, join(dir, "main.pdf"));
  cpSync(NEURIPS_STYLE, join(dir, "neurips.sty"));
  mkdirSync(join(dir, ".research"), { recursive: true });
}

function stageReviewFixture(dir) {
  const mainTex = readFileSync(join(dir, "main.tex"), "utf8");
  const findSpan = (quote) => {
    const from = mainTex.indexOf(quote);
    if (from < 0) throw new Error(`Quote not found in main.tex: ${quote}`);
    return { from, to: from + quote.length };
  };
  const q1 = "Attention turns a collection of token representations into context-sensitive representations by learning which pieces of information should interact.";
  const q2 = "The Transformer made a stronger design choice";
  const q3 = "That choice exposes parallel computation during training";
  const q4 = "Multiplicative variants made this retrieval efficient";
  const s1 = findSpan(q1);
  const s2 = findSpan(q2);
  const s3 = findSpan(q3);
  const s4 = findSpan(q4);

  const annotations = {
    schemaVersion: 2,
    rounds: [
      {
        number: 1,
        startedAt: "2026-12-10T18:00:00.000Z",
        settledAt: "2026-12-10T18:04:00.000Z",
        outcomes: { "ann-2": "accepted" },
      },
      {
        number: 2,
        startedAt: "2026-12-10T18:20:00.000Z",
        outcomes: { "ann-1": "proposed", "ann-3": "proposed", "ann-4": "proposed" },
      },
    ],
    annotations: [
      {
        id: "ann-1",
        number: 1,
        path: "main.tex",
        from: s1.from,
        to: s1.to,
        quote: q1,
        body: "Too abstract for the opening line; start with what the reader will be able to do",
        revision: {
          round: 2,
          state: "proposed",
          original: q1,
          text: q1.replace("by learning which", "by choosing which"),
          reason: "Opens with what the reader gets; the definition moves to the next sentence.",
          at: "2026-12-10T18:21:00.000Z",
        },
        authorId: "readme-author",
        authorName: "You",
        resolved: false,
        replies: [],
        createdAt: "2026-12-10T18:10:00.000Z",
        updatedAt: "2026-12-10T18:21:00.000Z",
      },
      {
        id: "ann-2",
        number: 2,
        path: "main.tex",
        from: s2.from,
        to: s2.to,
        quote: q2,
        body: "Say what the choice was before calling it stronger",
        revision: {
          round: 1,
          state: "accepted",
          original: q2,
          text: q2,
          reason: "Clarified the architectural trade-off up front.",
          at: "2026-12-10T18:03:00.000Z",
        },
        authorId: "readme-author",
        authorName: "You",
        resolved: false,
        replies: [],
        createdAt: "2026-12-10T17:55:00.000Z",
        updatedAt: "2026-12-10T18:03:00.000Z",
      },
      {
        id: "ann-3",
        number: 3,
        path: "main.tex",
        from: s3.from,
        to: s3.to,
        quote: q3,
        body: "Add one line contrasting this with a recurrent network",
        revision: {
          round: 2,
          state: "proposed",
          original: q3,
          text: "Unlike recurrent networks that process tokens sequentially, that choice exposes parallel computation during training",
          reason: "Makes the contrast with RNNs explicit.",
          at: "2026-12-10T18:22:00.000Z",
        },
        authorId: "readme-author",
        authorName: "You",
        resolved: false,
        replies: [],
        createdAt: "2026-12-10T18:12:00.000Z",
        updatedAt: "2026-12-10T18:22:00.000Z",
      },
      {
        id: "ann-4",
        number: 4,
        path: "main.tex",
        from: s4.from,
        to: s4.to,
        quote: q4,
        body: "Name the variants (dot-product, general)",
        revision: {
          round: 2,
          state: "proposed",
          original: q4,
          text: "Multiplicative variants (dot-product and general scoring) made this retrieval efficient",
          reason: "Names the two scoring functions introduced by Luong et al.",
          at: "2026-12-10T18:23:00.000Z",
        },
        authorId: "readme-author",
        authorName: "You",
        resolved: false,
        replies: [],
        createdAt: "2026-12-10T18:15:00.000Z",
        updatedAt: "2026-12-10T18:23:00.000Z",
      },
    ],
  };
  writeFileSync(join(dir, ".research/annotations.json"), JSON.stringify(annotations, null, 2));
}

function stagePapersFixture(dir) {
  const bundle = join(dir, ".research/papers/1706.03762");
  mkdirSync(bundle, { recursive: true });
  const paperMd = [
    "---",
    "title: Attention Is All You Need",
    "authors: Ashish Vaswani, Noam Shazeer, Niki Parmar, Jakob Uszkoreit, Llion Jones, Aidan N. Gomez, Lukasz Kaiser, Illia Polosukhin",
    "arxiv_id: \"1706.03762\"",
    "---",
    "",
    "# Attention Is All You Need",
    "",
    "## Overview",
    "",
    "Sequence transduction models have traditionally relied on recurrent or convolutional encoder-decoder networks linked by an attention mechanism. The Transformer replaces recurrence and convolution with self-attention layers alone, allowing all token positions to interact directly in constant path length while parallelizing training across the sequence.",
    "",
    "## Scaled Dot-Product Attention",
    "",
    "Given query, key, and value matrices $Q, K, V$ with key dimension $d_k$, the attention weights are computed by taking dot products of queries with keys, scaling by $1/\\sqrt{d_k}$ to keep gradients well-behaved, and applying a row-wise softmax:",
    "",
    "$$\\mathrm{Attention}(Q, K, V) = \\mathrm{softmax}\\!\\left(\\frac{QK^\\top}{\\sqrt{d_k}}\\right) V$$",
    "",
    "## Multi-Head Attention",
    "",
    "Rather than running a single attention function over $d_{\\text{model}}$-dimensional representations, the model projects queries, keys, and values into $h$ parallel subspaces. Each head attends to a different part of the representation space, and their concatenated outputs are projected back to $d_{\\text{model}}$.",
    "",
    "## Key Takeaways for This Draft",
    "",
    "- Every pair of positions communicates in $O(1)$ sequential steps instead of $O(n)$ recurrent steps.",
    "- Dense self-attention incurs $O(n^2)$ time and memory in sequence length $n$, motivating the sparse and IO-aware extensions surveyed in Section 1.",
    "",
  ].join("\n");
  writeFileSync(join(bundle, "paper.md"), paperMd);
}

function stageHistoryFixture(dir) {
  const mainPath = join(dir, "main.tex");
  const nowText = readFileSync(mainPath, "utf8");
  const oldOpening = "Attention turns a collection of token representations into context-sensitive representations by learning which pieces of information should interact.";
  const newOpening = "Readers will learn how attention turns a collection of token representations into context-sensitive representations by choosing which pieces of information interact.";
  const editedText = nowText.replace(oldOpening, newOpening);

  // Seed git versions so the History panel lists saved versions alongside activity entries.
  const gitEnv = {
    ...process.env,
    GIT_TERMINAL_PROMPT: "0",
    GIT_AUTHOR_NAME: "Lattice Tutorial",
    GIT_AUTHOR_EMAIL: "tutorial@lattice.invalid",
    GIT_COMMITTER_NAME: "Lattice Tutorial",
    GIT_COMMITTER_EMAIL: "tutorial@lattice.invalid",
  };
  run("git", ["init", "--quiet", "--initial-branch=main"], { cwd: dir, env: gitEnv });
  writeFileSync(join(dir, ".git/info/exclude"), "/*\n!/main.tex\n!/references.bib\n");

  const commits = [
    { msg: "Initial tutorial draft", date: "2026-12-08T14:00:00Z", text: nowText, files: ["main.tex", "references.bib"] },
    { msg: "Tighten Section 2 worked example", date: "2026-12-09T16:30:00Z", text: editedText, files: ["main.tex"] },
    { msg: "Clarify softmax temperature intuition", date: "2026-12-10T11:15:00Z", text: nowText, files: ["main.tex"] },
  ];
  for (const c of commits) {
    writeFileSync(mainPath, c.text);
    run("git", ["add", ...c.files], { cwd: dir, env: gitEnv });
    run("git", ["commit", "--quiet", "-m", c.msg], {
      cwd: dir,
      env: { ...gitEnv, GIT_AUTHOR_DATE: c.date, GIT_COMMITTER_DATE: c.date },
    });
  }
  writeFileSync(mainPath, editedText);

  const histDir = join(dir, ".research/history");
  mkdirSync(histDir, { recursive: true });
  const nowIso = new Date().toISOString();
  const earlierIso = new Date(Date.now() - 25 * 60_000).toISOString();
  const oldestIso = new Date(Date.now() - 48 * 60_000).toISOString();

  const entries = [
    {
      schemaVersion: 2,
      id: "readme-agent-1",
      label: "Rewrite the abstract's opening sentence",
      timestamp: nowIso,
      actor: "agent",
      kind: "agent",
      source: "agent",
      changes: [{ path: "main.tex", before: nowText, after: editedText }],
    },
    {
      schemaVersion: 2,
      id: "readme-cite-1",
      label: "Add Luong et al. (2015) to references.bib",
      timestamp: earlierIso,
      actor: "citation",
      kind: "citation",
      source: "citation",
      changes: [{ path: "references.bib", before: "", after: "@inproceedings{luong2015effective}\n" }],
    },
    {
      schemaVersion: 2,
      id: "readme-edit-1",
      label: "Edit main.tex",
      timestamp: oldestIso,
      actor: "user",
      kind: "edit",
      source: "editor",
      changes: [{ path: "main.tex", before: nowText, after: nowText }],
    },
  ];
  for (const entry of entries) {
    writeFileSync(join(histDir, `${entry.id}.json`), JSON.stringify(entry, null, 2));
  }
}

function main() {
  const opts = parseArgs(process.argv.slice(2));
  if (!existsSync(opts.app)) {
    throw new Error(`No GPUI binary at ${opts.app}. Build it first with: node scripts/gpui-build.mjs`);
  }
  mkdirSync(opts.out, { recursive: true });

  const scratchBase = existsSync("/Volumes/LatticeBuild")
    ? "/Volumes/LatticeBuild/tmp"
    : tmpdir();
  mkdirSync(scratchBase, { recursive: true });
  const scratch = mkdtempSync(join(scratchBase, "lattice-readme-shots-"));

  try {
    const pdfPath = opts.pdf ?? buildTutorialPdf(scratch);
    const selected = SHOTS.filter((s) => !opts.only || opts.only.has(s.name));
    if (selected.length === 0) throw new Error("No shots matched --only");

    for (const shot of selected) {
      const shotDir = join(scratch, shot.name);
      const projectDir = join(shotDir, "project");
      const homeDir = join(shotDir, "home");
      const stateDir = join(shotDir, "state");
      mkdirSync(homeDir, { recursive: true });
      mkdirSync(stateDir, { recursive: true });

      stageBaseProject(projectDir, pdfPath);
      if (shot.name === "review") stageReviewFixture(projectDir);
      if (shot.name === "papers") stagePapersFixture(projectDir);
      if (shot.name === "history") stageHistoryFixture(projectDir);

      const pngPath = join(shotDir, `${shot.name}.png`);
      const jsonPath = join(shotDir, `${shot.name}.json`);
      const webpPath = join(opts.out, `${shot.name}.webp`);

      console.log(`Capturing ${shot.name} (${shot.theme})...`);
      const env = {
        ...process.env,
        HOME: homeDir,
        LATTICE_GPUI_STATE_DIR: stateDir,
        LATTICE_GPUI_TAURI_STORAGE: "",
        LATTICE_APPEARANCE: shot.theme,
        LATTICE_WINDOW_SIZE: "1440x940",
        LATTICE_README_SHOT: shot.name,
        LATTICE_SHOT_OUT: pngPath,
        GPUI_LAB_IGNORE_OCCLUSION: "1",
        GPUI_LAB_ASSUME_KEY: "1",
      };
      const res = spawnSync(opts.app, [projectDir, "--scenario", "readme-shots", "--out", jsonPath], {
        cwd: shotDir,
        env,
        timeout: 180_000,
        encoding: "utf8",
      });
      if (res.error) throw new Error(`${shot.name}: failed to run app: ${res.error.message}`);
      if (!existsSync(jsonPath)) {
        throw new Error(`${shot.name}: no result JSON (exit ${res.status}):\n${(res.stderr || "").slice(-2000)}`);
      }
      const result = JSON.parse(readFileSync(jsonPath, "utf8"));
      if (result.error) throw new Error(`${shot.name}: scenario failed: ${result.error}`);
      if (!existsSync(pngPath)) throw new Error(`${shot.name}: PNG missing at ${pngPath}`);

      run("cwebp", ["-quiet", "-q", "90", "-m", "6", pngPath, "-o", webpPath]);
      console.log(`  wrote ${webpPath}`);
    }
  } finally {
    if (!opts.keepScratch) {
      rmSync(scratch, { recursive: true, force: true });
    } else {
      console.log(`Kept scratch directory: ${scratch}`);
    }
  }
}

main();
