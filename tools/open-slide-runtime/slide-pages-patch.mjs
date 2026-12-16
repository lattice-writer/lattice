// The deck's page list in the editor's slide route, taken in the same render
// that loads the deck.
//
// Upstream keeps the pages in state of their own, so a reorder, duplicate or
// delete shows before its file write comes back as a new module, and copies
// each loaded module's pages into that state from an effect. The render that
// first has the module therefore still has no pages and draws the "Nothing to
// show" empty state, which the effect replaces only after it has painted: every
// deck flashed that empty state as it opened. Copying the pages during render
// instead, React's pattern for state that follows a changed input, has React
// discard that render and draw again before anything is painted.

import { moduleFilePath, replaceRequired } from "./patch-contract.mjs";

const SLIDE_ROUTE = "/@open-slide/core/src/app/routes/slide.tsx";

// The deck state carries the route's slide id with its pages, and the effect
// reads it from a ref that the render has already set to the current id, so
// the render-time copy tags the pages with the same id.
const PAGES_FROM_EFFECT = `  const [deck, setDeck] = useState({ slideId, pages: modulePages });
  useEffect(() => {
    setDeck({ slideId: routedRef.current, pages: modulePages });
  }, [modulePages]);
`;

const PAGES_DURING_RENDER = `  const [deck, setDeck] = useState({ slideId, pages: modulePages });
  const [pagesFrom, setPagesFrom] = useState(modulePages);
  if (pagesFrom !== modulePages) {
    setPagesFrom(modulePages);
    setDeck({ slideId, pages: modulePages });
  }
`;

export function transformOpenSlideSlidePages(source, id) {
  if (!moduleFilePath(id).endsWith(SLIDE_ROUTE)) return null;
  return replaceRequired(source, PAGES_FROM_EFFECT, PAGES_DURING_RENDER, "slide route page list");
}
