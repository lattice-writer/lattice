/**
 * The folders outside the project the writer lets the Agent read, as the
 * owner reports them (`agent:read-folders`, `agent/surface/read_folders.rs`):
 * they go into the Agent's context as `readableFolders`.
 */

/** The owner's `agent:read-folders` payload: absolute folder paths. */
export function readFoldersOf(payload: unknown): readonly string[] {
  const folders = (payload as { folders?: unknown } | null)?.folders;
  return Array.isArray(folders) ? folders.filter((folder): folder is string => typeof folder === "string" && folder.length > 0) : [];
}
