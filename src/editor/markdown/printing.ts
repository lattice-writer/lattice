import { createContext } from "react";

/**
 * True inside the print of a document (`engine/print-view.tsx`): paper has no
 * viewport, so media read only as it nears the viewport is read at once.
 */
export const Printing = createContext(false);
