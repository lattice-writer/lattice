import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { FONTS_WAIT_MS, whenDrawn } from "./drawn";

let layouts = 0;
let fontsLoaded: () => void = () => {};

/** A page whose fonts load when the test says, counting its layouts. */
function stubDocument() {
  layouts = 0;
  const ready = new Promise<void>((resolve) => { fontsLoaded = resolve; });
  vi.stubGlobal("document", {
    documentElement: { get offsetHeight() { layouts += 1; return 0; } },
    fonts: { ready },
  });
}

/** One message's turn of the event loop, the kind of task `whenDrawn` waits for. */
function nextMessage() {
  return new Promise<void>((resolve) => {
    const channel = new MessageChannel();
    channel.port1.onmessage = () => {
      channel.port1.close();
      resolve();
    };
    channel.port2.postMessage(null);
  });
}

/** Let queued messages and promise callbacks run. */
async function settle() {
  for (let turn = 0; turn < 20; turn += 1) await nextMessage();
}

describe("whenDrawn", () => {
  beforeEach(stubDocument);
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("says the page has drawn once it is laid out in its loaded fonts, not before", async () => {
    const post = vi.fn();
    whenDrawn(post);
    expect(post).not.toHaveBeenCalled();
    await settle();
    expect(layouts).toBe(1);
    expect(post).not.toHaveBeenCalled();
    fontsLoaded();
    await settle();
    expect(post).toHaveBeenCalledTimes(1);
    expect(layouts).toBe(2);
  });

  it("says nothing once cancelled", async () => {
    const post = vi.fn();
    whenDrawn(post)();
    fontsLoaded();
    await settle();
    expect(post).not.toHaveBeenCalled();
    expect(layouts).toBe(0);
  });

  it("says the page has drawn when a font never settles, after the longest wait", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const post = vi.fn();
    whenDrawn(post);
    await settle();
    vi.advanceTimersByTime(FONTS_WAIT_MS - 1);
    expect(post).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    expect(post).toHaveBeenCalledTimes(1);
    fontsLoaded();
    await settle();
    expect(post).toHaveBeenCalledTimes(1);
  });
});
