/** Whether what is drawn here lies on a dark page. A print is on paper, whatever the window wears. */
import { useContext, useSyncExternalStore } from "react";
import { Printing } from "../../printing";

function subscribe(changed: () => void): () => void {
  const observer = new MutationObserver(changed);
  observer.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
  return () => observer.disconnect();
}

export function useDarkPage(): boolean {
  const printing = useContext(Printing);
  const dark = useSyncExternalStore(subscribe, () => document.documentElement.dataset.theme === "dark");
  return dark && !printing;
}
