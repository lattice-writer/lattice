import type { SoundName } from "cuelume";
import { chunk } from "../lib/lazy-chunk";

/**
 * Semantic cues are deliberately narrower than Cuelume's full interaction
 * palette. Routine clicks, navigation, editing, and automatic builds stay
 * silent; callers opt in only when a user-requested operation has finished:
 * a build the writer asked for, or a progress toast settling (app-log-store).
 */
const SOUND_BY_CUE = {
  success: "ready",
  error: "error",
} as const satisfies Record<string, SoundName>;

export type InterfaceSoundCue = keyof typeof SOUND_BY_CUE;

type Cuelume = typeof import("cuelume");

/** Unset in a window that never configures sounds, which keeps Cuelume's own defaults. */
let preference: boolean | undefined;

function applyPreference(cuelume: Cuelume): void {
  if (preference === undefined) return;
  cuelume.setVolume(0.5);
  cuelume.setEnabled(preference);
}

// Cuelume is ~27 KB and no cue can sound before the window is up, so it stays
// out of the eager JavaScript.
const loadCuelume = chunk(() => import("cuelume"));

/**
 * Calls `act` in the caller's own stack once Cuelume is in, since a WebView may
 * only start audio from a user gesture. Optional feedback: a failed load or an
 * audio error never turns a completed operation into a failure.
 *
 * Callers waiting on the load run in the order they asked, so the preference set
 * at startup is applied before any cue.
 */
function withCuelume(act: (cuelume: Cuelume) => void): void {
  const guarded = (cuelume: Cuelume) => {
    try {
      act(cuelume);
    } catch {
      // Audio is unavailable here.
    }
  };
  const loaded = loadCuelume.loaded();
  if (loaded) guarded(loaded);
  else void loadCuelume().then(guarded, () => {});
}

/** Called at startup, which also loads Cuelume ahead of the first cue. */
export function configureInterfaceSounds(enabled: boolean): void {
  preference = enabled;
  withCuelume(applyPreference);
}

export function playInterfaceSound(cue: InterfaceSoundCue): void {
  withCuelume((cuelume) => cuelume.play(SOUND_BY_CUE[cue]));
}
