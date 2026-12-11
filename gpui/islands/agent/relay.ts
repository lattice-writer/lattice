import type { KeyCombo } from "../../../src/app/key-combos";

/**
 * The app's shortcuts the host relays to this page (`host:relay`, as
 * `meta+shift+KeyK` combinations) in the command table's own form, so the
 * Tauri app's `useSynaraHostShortcuts` tells each Synara frame which keys
 * to hand back. A key it hands back is dispatched on the frame's element,
 * where the bridge's own listener sends it to GPUI.
 */
export function relayCombos(relay: readonly string[], primaryIsMeta: boolean): Required<KeyCombo>[] {
  const named: Record<string, string> = {
    Comma: ",", Period: ".", Slash: "/", Backslash: "\\", BracketLeft: "[", BracketRight: "]",
    Semicolon: ";", Quote: "'", Minus: "-", Equal: "=", Backquote: "`", Space: " ",
  };
  return relay.flatMap((combo) => {
    const parts = combo.split("+");
    const code = parts.pop() ?? "";
    const has = (name: string) => parts.includes(name);
    let key = /^Key[A-Z]$/.test(code) ? code.slice(3).toLowerCase()
      : /^Digit\d$/.test(code) ? code.slice(5)
        : named[code] ?? code.replace(/^Arrow/, "arrow").toLowerCase();
    if (code === "Slash" && has("shift")) key = "?";
    if (!key) return [];
    const meta = has("meta");
    const ctrl = has("ctrl");
    return [{
      key,
      mod: primaryIsMeta ? meta : ctrl,
      ctrl: primaryIsMeta ? ctrl : false,
      shift: has("shift"),
      alt: has("alt"),
    }];
  });
}
