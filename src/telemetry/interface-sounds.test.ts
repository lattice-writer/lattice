import { beforeEach, describe, expect, it, vi } from "vitest";

const cuelume = vi.hoisted(() => ({ play: vi.fn(), setEnabled: vi.fn(), setVolume: vi.fn() }));

vi.mock("cuelume", () => cuelume);

/** A fresh window: Cuelume not loaded, no preference. */
async function freshSounds() {
  vi.resetModules();
  return import("./interface-sounds");
}

describe("interface sounds", () => {
  beforeEach(() => vi.resetAllMocks());

  it("applies the global preference before a cue asked for while Cuelume is still loading", async () => {
    const { configureInterfaceSounds, playInterfaceSound } = await freshSounds();

    configureInterfaceSounds(false);
    playInterfaceSound("success");

    await vi.waitFor(() => expect(cuelume.play).toHaveBeenCalled());
    expect(cuelume.setVolume).toHaveBeenCalledWith(0.5);
    expect(cuelume.setEnabled).toHaveBeenCalledWith(false);
    expect(cuelume.setEnabled.mock.invocationCallOrder[0]).toBeLessThan(cuelume.play.mock.invocationCallOrder[0]);
  });

  it("maps app outcomes to restrained semantic cues, at once when Cuelume is in", async () => {
    const { configureInterfaceSounds, playInterfaceSound } = await freshSounds();
    configureInterfaceSounds(true);
    await vi.waitFor(() => expect(cuelume.setEnabled).toHaveBeenCalled());

    playInterfaceSound("success");
    playInterfaceSound("error");

    expect(cuelume.play.mock.calls).toEqual([["ready"], ["error"]]);
  });

  it("never lets unavailable audio break the completed operation", async () => {
    const { configureInterfaceSounds, playInterfaceSound } = await freshSounds();
    configureInterfaceSounds(true);
    await vi.waitFor(() => expect(cuelume.setEnabled).toHaveBeenCalled());
    cuelume.play.mockImplementationOnce(() => { throw new Error("AudioContext unavailable"); });

    expect(() => playInterfaceSound("success")).not.toThrow();
  });
});
