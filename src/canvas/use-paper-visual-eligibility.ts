import { useCallback, useReducer } from "react";

type Report = { path: string; text: string; reason: string | null } | null;

// Why a Paper's full text cannot open visually, kept only for the exact file and
// text it was reported on, so a reason never outlives its reading.
export function usePaperVisualEligibility(active: boolean, path: string, text: string) {
  const [reported, update] = useReducer((current: Report, next: (current: Report) => Report) => next(current), null);
  const reportPaperVisualEligibility = useCallback((reason: string | null) => {
    update((current) => {
      if (!active) return null;
      const unchanged = current?.path === path && current.text === text && current.reason === reason;
      return unchanged ? current : { path, text, reason };
    });
  }, [active, path, text]);
  const paperVisualEligibilityReason = active && reported?.path === path && reported.text === text ? reported.reason : null;
  return { paperVisualEligibilityReason, reportPaperVisualEligibility };
}
