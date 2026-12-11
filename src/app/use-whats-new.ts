import { useEffect, useState } from "react";
import { announceUpdate } from "./whats-new";

/**
 * Whether the release notes sheet is open. The first launch after an update
 * announces it with a toast that opens the sheet; the palette opens it any
 * time.
 */
export function useWhatsNew() {
  const [open, setOpen] = useState(false);
  useEffect(() => announceUpdate(() => setOpen(true)), []);
  return { open, setOpen };
}
