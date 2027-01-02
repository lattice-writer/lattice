import type { ReviewPanel } from "./review-mode-extension";

export type ReviewBarOverleafControls = Readonly<{
  linked: boolean;
  enabled: boolean;
  available: boolean;
  active: boolean;
  checking: boolean;
  toggling?: boolean;
  blockedCount?: number;
  reason: string | null;
  lastChecked: string | null;
  autoMoveAgentEdits: boolean;
  remoteCount: number;
  canAcceptRemote: boolean;
  onRemoteStep?: (view: ReviewPanel["view"], direction: 1 | -1) => void;
  onRemoteAcceptAll?: () => void;
  onRemoteRejectAll?: () => void;
  onToggle: (enabled: boolean) => void;
  onRefresh: () => void;
  onOpenSettings?: () => void;
  onMoveAllAgentEdits?: () => void;
}>;

let overleafControls: ReviewBarOverleafControls | null = null;
const overleafControlListeners = new Set<() => void>();

export function setReviewBarOverleafControls(next: ReviewBarOverleafControls | null) {
  overleafControls = next;
  for (const listener of overleafControlListeners) listener();
}

export function getReviewBarOverleafControls(): ReviewBarOverleafControls | null {
  return overleafControls;
}

export function subscribeReviewBarOverleafControls(listener: () => void) {
  overleafControlListeners.add(listener);
  return () => void overleafControlListeners.delete(listener);
}
