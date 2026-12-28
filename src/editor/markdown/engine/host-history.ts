/**
 * How the editor's own extensions and chrome reach the host an editor
 * instance serves: history, which belongs to the host, and writing a pending
 * edit before a drag's drop (chrome/item-drag.ts).
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { Extension, type Editor } from "@tiptap/core";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";

type Served = { props: Pick<VisualMarkdownEditorProps, "onUndo" | "onRedo"> };
/** The host is installed once the editor exists (the load effect). */
type HostStorage = { host: Served | null; flush?: () => void };

const storageOf = (editor: Editor | null | undefined) => (editor?.storage as unknown as { latticeHost?: HostStorage } | undefined)?.latticeHost;

export const hostOf = <Host extends Served>(editor: Editor | null | undefined) => (storageOf(editor)?.host ?? null) as Host | null;

export function attachHost<Host extends Served>(editor: Editor, host: Host, publish: (host: Host) => void) {
  const storage = storageOf(editor)!;
  storage.host = host;
  storage.flush = () => publish(host);
}

/** Write a pending edit now. */
export const flushPendingEdit = (editor: Editor | null | undefined) => storageOf(editor)?.flush?.();

/** Undo and redo publish the pending edit, then ask the host. */
export const hostHistory = <Host extends Served>(publish: (host: Host) => void) => Extension.create<object, HostStorage>({
  name: "latticeHost",
  addStorage: () => ({ host: null }),
  addKeyboardShortcuts() {
    const delegate = (command: "onUndo" | "onRedo") => () => {
      const host = this.storage.host as Host | null;
      if (!host) return false;
      publish(host);
      return host.props[command]();
    };
    return { "Mod-z": delegate("onUndo"), "Mod-Shift-z": delegate("onRedo"), "Mod-y": delegate("onRedo") };
  },
});
