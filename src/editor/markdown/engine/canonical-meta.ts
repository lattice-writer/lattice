/**
 * The transaction meta that marks a document the host handed over (a file
 * opened, or canonical text coming back), as opposed to an edit. Plugins that
 * keep positions of their own read it to find them again in the new text.
 */
export const CANONICAL = "latticeCanonicalMarkdown";
