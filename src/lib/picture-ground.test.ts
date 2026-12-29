import { gunzipSync } from "node:zlib";
import { describe, expect, it } from "vitest";
import { looksLikePaper } from "./picture-ground";
import fixtures from "./picture-ground-fixtures.json";

/**
 * Each fixture is what `markPaper` read in WebKit from a real picture: 64×64
 * RGBA, gzipped, in base64. The charts are matplotlib's and the tutorial's
 * attention diagram, the photographs NASA's (public domain), the screens
 * Lattice's own.
 */
const samples = (name: keyof typeof fixtures) => new Uint8Array(gunzipSync(Buffer.from(fixtures[name], "base64")));

// The stated intent: a dark theme turns over white-ground pictures only; photographs and pictures
// drawn for a dark ground keep their colours.
describe("looksLikePaper", () => {
  it.each(["chart-line", "chart-bar", "chart-scatter", "chart-transparent", "chart-diagram", "screen-editor", "screen-settings"] as const)(
    "takes %s for a picture on white",
    (name) => expect(looksLikePaper(samples(name))).toBe(true),
  );

  it.each(["photo-earthrise", "photo-earth", "photo-moon", "screen-editor-dark", "light-ink-on-nothing"] as const)(
    "leaves %s its colours",
    (name) => expect(looksLikePaper(samples(name))).toBe(false),
  );
});
