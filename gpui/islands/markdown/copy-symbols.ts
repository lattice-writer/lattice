/**
 * md:copy-symbols  the app's Copy Without LaTeX: the page's selection as the symbols shown.
 * The editor answers only while it has the keys (formula-part/).
 */
import { COPY_SYMBOLS_EVENT } from "../../../src/editor/markdown/engine/formula-part/copy-symbols-event";
import type {} from "../shared/host";

window.latticeHost?.on("md:copy-symbols", () => window.dispatchEvent(new Event(COPY_SYMBOLS_EVENT)));
