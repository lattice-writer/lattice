import { invoke } from "@tauri-apps/api/core";
import type { RefObject } from "react";
import { reviewHunks, type ReviewHunk } from "../history/review-mode-diff";
import { reviewMode } from "../history/review-mode-store";

export const normalizeLf = (text: string) => text.replace(/\r\n?/g, "\n");

export function detectUniformLineEnding(text: string): "\r\n" | "\r" | "\n" {
  let hasCrlf = false;
  let hasBareCr = false;
  let hasBareLf = false;
  for (let i = 0; i < text.length; i += 1) {
    const ch = text.charCodeAt(i);
    if (ch === 13) {
      if (text.charCodeAt(i + 1) === 10) {
        hasCrlf = true;
        i += 1;
      } else {
        hasBareCr = true;
      }
    } else if (ch === 10) {
      hasBareLf = true;
    }
  }
  if (hasCrlf && !hasBareCr && !hasBareLf) return "\r\n";
  if (hasBareCr && !hasCrlf && !hasBareLf) return "\r";
  return "\n";
}

export function applyUniformLineEnding(lfText: string, ending: "\r\n" | "\r" | "\n"): string {
  if (ending === "\r\n") return lfText.replace(/\n/g, "\r\n");
  if (ending === "\r") return lfText.replace(/\n/g, "\r");
  return lfText;
}

/* eslint-disable-next-line lingui/no-unlocalized-strings -- internal localStorage sentinel */
export const UNKNOWN_HOLD_BASE = "__unknown__";
export const heldAgentStorageKey = (root: string) => `lattice.overleaf.held-agent-paths.v1:${root}`;
export const unpromotedStorageKey = (root: string) => `lattice.overleaf.unpromoted-paths.v1:${root}`;
export const holdBaseStorageKey = (root: string) => `lattice.overleaf.hold-base-fingerprints.v1:${root}`;

function readPathSet(key: string): Set<string> {
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return new Set();
    const parsed: unknown = JSON.parse(raw);
    return Array.isArray(parsed)
      ? new Set(parsed.filter((item): item is string => typeof item === "string" && item.length > 0))
      : new Set();
  } catch {
    return new Set();
  }
}

export function readHoldBaseFingerprints(root: string): Map<string, string> {
  try {
    const raw = localStorage.getItem(holdBaseStorageKey(root));
    if (!raw) return new Map();
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return new Map();
    const map = new Map<string, string>();
    for (const [key, value] of Object.entries(parsed)) {
      if (key.length > 0 && typeof value === "string" && value.length > 0) {
        map.set(key, value);
      }
    }
    return map;
  } catch {
    return new Map();
  }
}

export const readHeldAgentPaths = (root: string) => readPathSet(heldAgentStorageKey(root));
export const readUnpromotedPaths = (root: string) => readPathSet(unpromotedStorageKey(root));

const SHA256_K = new Uint32Array([
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
  0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
  0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
  0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
  0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
  0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
  0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
  0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
]);
const sha256W = new Uint32Array(64);
const utf8Encoder = new TextEncoder();

export function sha256Hex(text: string): string {
  const bytes = utf8Encoder.encode(text);
  const bitLen = bytes.length * 8;
  const paddedLen = Math.ceil((bytes.length + 9) / 64) * 64;
  const padded = new Uint8Array(paddedLen);
  padded.set(bytes);
  padded[bytes.length] = 0x80;
  const view = new DataView(padded.buffer);
  view.setUint32(paddedLen - 8, Math.floor(bitLen / 0x100000000), false);
  view.setUint32(paddedLen - 4, bitLen >>> 0, false);

  let h0 = 0x6a09e667;
  let h1 = 0xbb67ae85;
  let h2 = 0x3c6ef372;
  let h3 = 0xa54ff53a;
  let h4 = 0x510e527f;
  let h5 = 0x9b05688c;
  let h6 = 0x1f83d9ab;
  let h7 = 0x5be0cd19;

  for (let offset = 0; offset < paddedLen; offset += 64) {
    for (let i = 0; i < 16; i += 1) {
      sha256W[i] = view.getUint32(offset + i * 4, false);
    }
    for (let i = 16; i < 64; i += 1) {
      const x = sha256W[i - 15]!;
      const y = sha256W[i - 2]!;
      const s0 = ((x >>> 7) | (x << 25)) ^ ((x >>> 18) | (x << 14)) ^ (x >>> 3);
      const s1 = ((y >>> 17) | (y << 15)) ^ ((y >>> 19) | (y << 13)) ^ (y >>> 10);
      sha256W[i] = (sha256W[i - 16]! + s0 + sha256W[i - 7]! + s1) >>> 0;
    }
    let a = h0;
    let b = h1;
    let c = h2;
    let d = h3;
    let e = h4;
    let f = h5;
    let g = h6;
    let h = h7;
    for (let i = 0; i < 64; i += 1) {
      const S1 = ((e >>> 6) | (e << 26)) ^ ((e >>> 11) | (e << 21)) ^ ((e >>> 25) | (e << 7));
      const ch = (e & f) ^ (~e & g);
      const temp1 = (h + S1 + ch + SHA256_K[i]! + sha256W[i]!) >>> 0;
      const S0 = ((a >>> 2) | (a << 30)) ^ ((a >>> 13) | (a << 19)) ^ ((a >>> 22) | (a << 10));
      const maj = (a & b) ^ (a & c) ^ (b & c);
      const temp2 = (S0 + maj) >>> 0;
      h = g;
      g = f;
      f = e;
      e = (d + temp1) >>> 0;
      d = c;
      c = b;
      b = a;
      a = (temp1 + temp2) >>> 0;
    }
    h0 = (h0 + a) >>> 0;
    h1 = (h1 + b) >>> 0;
    h2 = (h2 + c) >>> 0;
    h3 = (h3 + d) >>> 0;
    h4 = (h4 + e) >>> 0;
    h5 = (h5 + f) >>> 0;
    h6 = (h6 + g) >>> 0;
    h7 = (h7 + h) >>> 0;
  }
  return [h0, h1, h2, h3, h4, h5, h6, h7].map((v) => v.toString(16).padStart(8, "0")).join("");
}

function utf8Offsets(text: string, positions: readonly number[]): Map<number, number> {
  const sorted = Array.from(new Set(positions)).sort((a, b) => a - b);
  const map = new Map<number, number>();
  let cursor = 0;
  let bytes = 0;
  for (const pos of sorted) {
    const clamped = Math.max(0, Math.min(pos, text.length));
    if (clamped > cursor) {
      bytes += utf8Encoder.encode(text.slice(cursor, clamped)).byteLength;
      cursor = clamped;
    }
    map.set(pos, bytes);
  }
  return map;
}

export function toLocalHunkInputs(base: string, current: string, hunks: readonly ReviewHunk[]) {
  const baseMap = utf8Offsets(base, hunks.flatMap((h) => [h.baseFrom, h.baseTo]));
  const curMap = utf8Offsets(current, hunks.flatMap((h) => [h.from, h.to]));
  return hunks.map((hunk) => ({
    baseFrom: baseMap.get(hunk.baseFrom) ?? 0,
    baseTo: baseMap.get(hunk.baseTo) ?? 0,
    from: curMap.get(hunk.from) ?? 0,
    to: curMap.get(hunk.to) ?? 0,
    removed: base.slice(hunk.baseFrom, hunk.baseTo),
    added: current.slice(hunk.from, hunk.to),
  }));
}

export type ReleaseHeldContext = {
  root: string;
  stillCurrent: () => boolean;
  isCancelled: () => boolean;
  activeFileRef: RefObject<string>;
  sourceRef: RefObject<string>;
  savedSourceRef: RefObject<string>;
  promotingPathsRef: RefObject<Map<string, symbol>>;
  pausedForTogglePathsRef: RefObject<Set<string>>;
  externalChangesRef: RefObject<Map<string, symbol>>;
  heldAgentPathsRef: RefObject<Set<string>>;
  unpromotedPathsRef: RefObject<Set<string>>;
  holdBaseFingerprintsRef: RefObject<Map<string, string>>;
  holdBaseMatches: (path: string, base: string) => boolean;
  persistHeldAgentPaths: (root: string | undefined) => void;
  safeResumeRealtimePaths: (paths: readonly string[]) => void;
  bumpExternalChangeGeneration: () => void;
};

export async function checkReleaseActiveHeldPath(
  ctx: ReleaseHeldContext,
  targetPath: string,
  base: string,
  snapshotSource: string,
  tokenBefore: symbol | undefined,
): Promise<void> {
  const disk = await invoke<string>("read_project_file", { path: targetPath, projectRoot: ctx.root }).catch(() => null);
  if (ctx.isCancelled() || !ctx.stillCurrent()) return;
  const guardsPass = () => (
    ctx.activeFileRef.current === targetPath
    && !ctx.promotingPathsRef.current.has(targetPath)
    && !ctx.pausedForTogglePathsRef.current.has(targetPath)
    && ctx.sourceRef.current === snapshotSource
    && ctx.sourceRef.current === ctx.savedSourceRef.current
    && reviewMode.baseFor(targetPath) === base
    && ctx.externalChangesRef.current.get(targetPath) === tokenBefore
  );
  if (disk === null) {
    const stat = await invoke<{ exists?: boolean }>("stat_project_file", { path: targetPath }).catch(() => null);
    if (ctx.isCancelled() || !ctx.stillCurrent() || !stat || stat.exists !== false || !guardsPass()) return;
    ctx.heldAgentPathsRef.current.delete(targetPath);
    ctx.unpromotedPathsRef.current.delete(targetPath);
    ctx.holdBaseFingerprintsRef.current.delete(targetPath);
    ctx.persistHeldAgentPaths(ctx.root);
    ctx.safeResumeRealtimePaths([targetPath]);
    ctx.bumpExternalChangeGeneration();
    return;
  }
  const diskLf = normalizeLf(disk);
  if (!guardsPass() || !ctx.holdBaseMatches(targetPath, base) || diskLf !== normalizeLf(snapshotSource) || reviewHunks(base, diskLf).length !== 0) {
    return;
  }
  ctx.heldAgentPathsRef.current.delete(targetPath);
  ctx.unpromotedPathsRef.current.delete(targetPath);
  ctx.holdBaseFingerprintsRef.current.delete(targetPath);
  ctx.externalChangesRef.current.delete(targetPath);
  ctx.persistHeldAgentPaths(ctx.root);
  ctx.safeResumeRealtimePaths([targetPath]);
  ctx.bumpExternalChangeGeneration();
}

export async function checkReleaseNonActiveHeldPaths(
  ctx: ReleaseHeldContext,
  items: readonly { path: string; base: string; tokenBefore: symbol | undefined }[],
): Promise<void> {
  const clean: string[] = [];
  for (const item of items) {
    if (ctx.isCancelled() || !ctx.stillCurrent()) return;
    if (ctx.promotingPathsRef.current.has(item.path) || ctx.pausedForTogglePathsRef.current.has(item.path) || ctx.activeFileRef.current === item.path) continue;
    const disk = await invoke<string>("read_project_file", { path: item.path, projectRoot: ctx.root }).catch(() => null);
    if (ctx.isCancelled() || !ctx.stillCurrent()) return;
    if (disk === null) {
      const stat = await invoke<{ exists?: boolean }>("stat_project_file", { path: item.path }).catch(() => null);
      if (ctx.isCancelled() || !ctx.stillCurrent()) return;
      if (
        stat && stat.exists === false
        && !ctx.promotingPathsRef.current.has(item.path)
        && !ctx.pausedForTogglePathsRef.current.has(item.path)
        && ctx.activeFileRef.current !== item.path
        && ctx.externalChangesRef.current.get(item.path) === item.tokenBefore
      ) {
        ctx.heldAgentPathsRef.current.delete(item.path);
        ctx.unpromotedPathsRef.current.delete(item.path);
        ctx.holdBaseFingerprintsRef.current.delete(item.path);
        clean.push(item.path);
      }
      continue;
    }
    if (
      ctx.promotingPathsRef.current.has(item.path)
      || ctx.pausedForTogglePathsRef.current.has(item.path)
      || ctx.activeFileRef.current === item.path
      || ctx.externalChangesRef.current.get(item.path) !== item.tokenBefore
      || reviewMode.baseFor(item.path) !== item.base
      || !ctx.holdBaseMatches(item.path, item.base)
    ) continue;
    if (reviewHunks(item.base, normalizeLf(disk)).length === 0) {
      ctx.heldAgentPathsRef.current.delete(item.path);
      ctx.unpromotedPathsRef.current.delete(item.path);
      ctx.holdBaseFingerprintsRef.current.delete(item.path);
      ctx.externalChangesRef.current.delete(item.path);
      clean.push(item.path);
    }
  }
  if (!ctx.isCancelled() && ctx.stillCurrent() && clean.length > 0) {
    ctx.persistHeldAgentPaths(ctx.root);
    ctx.safeResumeRealtimePaths(clean);
    ctx.bumpExternalChangeGeneration();
  }
}
