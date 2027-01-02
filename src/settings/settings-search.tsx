import { type ReactNode, type Ref, useRef, useState } from "react";
import { FluidHoverSurface } from "../components/ui/fluid-hover-surface";
import { useLingui } from "@lingui/react/macro";
import { SearchField } from "../components/ui/search-field";
import { searchSettings, settingsEntryKey, type SettingsSearchEntry } from "./settings-search-index";

/**
 * The search at the top of the Settings sidebar. While it holds a query its
 * results take the place of the page list; Up/Down move through them and
 * Enter opens one, as a click does. The field stays put while the list under
 * it (the results, or the pages passed as children) scrolls.
 */
export function SettingsSearch({ inputRef, ...props }: {
  inputRef?: Ref<HTMLInputElement>;
  /** Settings opens here, as typing is how most people look for a setting: unless it opens covered. */
  autoFocus?: boolean;
  entries: readonly SettingsSearchEntry[];
  query: string;
  onQueryChange: (query: string) => void;
  /** The key of the entry last opened, marked among the results. */
  current: string | null;
  onOpen: (entry: SettingsSearchEntry) => void;
  children?: ReactNode;
}) {
  const { t } = useLingui();
  const [active, setActive] = useState(0);
  const results = searchSettings(props.entries, props.query);
  const activeIndex = Math.min(active, Math.max(0, results.length - 1));
  const searching = props.query.trim().length > 0;
  const listRef = useRef<HTMLDivElement>(null);
  // Where the pointer last was over a result. Rows the keys scroll under a
  // resting pointer report the same place, and must not take the choice.
  const pointer = useRef<string | null>(null);
  // A new query starts at the top, not where the last list was scrolled to.
  const changeQuery = (query: string) => {
    if (listRef.current) listRef.current.scrollTop = 0;
    props.onQueryChange(query);
  };
  return (
    <>
      <SearchField
        ref={inputRef}
        autoFocus={props.autoFocus ?? true}
        controlSize="compact"
        containerClassName="settings-search"
        aria-label={t`Search settings`}
        placeholder={t`Search`}
        value={props.query}
        aria-controls={searching ? "settings-search-results" : undefined}
        aria-activedescendant={searching && results.length ? `settings-search-result-${activeIndex}` : undefined}
        onChange={(event) => {
          setActive(0);
          changeQuery(event.target.value);
        }}
        onClear={() => changeQuery("")}
        onKeyDown={(event) => {
          if (!results.length) return;
          if (event.key === "ArrowDown" || event.key === "ArrowUp") {
            const step = event.key === "ArrowDown" ? 1 : -1;
            const next = Math.max(0, Math.min(activeIndex + step, results.length - 1));
            pointer.current = null;
            setActive(next);
            document.getElementById(`settings-search-result-${next}`)?.scrollIntoView?.({ block: "nearest" });
          } else if (event.key === "Enter") props.onOpen(results[activeIndex]);
          else return;
          event.preventDefault();
        }}
      />
      <div className="settings-nav-list fluid-hover-surface" ref={listRef}>
        <FluidHoverSurface selector=".settings-nav-group > button" preserveSelection follow={null} />
        {searching && (
          <div className="settings-search-results" id="settings-search-results" role="listbox" aria-label={t`Matching settings`}>
            {results.map((entry, index) => (
              <button
                key={settingsEntryKey(entry)}
                id={`settings-search-result-${index}`}
                type="button"
                role="option"
                tabIndex={-1}
                aria-selected={index === activeIndex}
                aria-current={settingsEntryKey(entry) === props.current ? "true" : undefined}
                className={index === activeIndex ? "active" : ""}
                onMouseMove={(event) => {
                  const at = `${event.screenX},${event.screenY}`;
                  if (pointer.current !== null && pointer.current !== at) setActive(index);
                  pointer.current = at;
                }}
                onClick={() => props.onOpen(entry)}
              >
                <span className="settings-search-result-label">{entry.label}</span>
                <span className="settings-search-result-place">{entry.place}</span>
              </button>
            ))}
            {!results.length && <p className="settings-search-empty">{t`No matching settings`}</p>}
          </div>
        )}
        {props.children}
      </div>
    </>
  );
}
