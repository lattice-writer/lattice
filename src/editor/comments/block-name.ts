import { t } from "@lingui/core/macro";
import { blockFileName, quotedBlock } from "./drawn-blocks";

/** What a note on one picture or page calls its passage, by its file; null for a note on text. */
export function blockName(quote: string): string | null {
  const block = quotedBlock(quote);
  if (!block) return null;
  const name = blockFileName(block);
  if (block.kind === "page") return name ? t`HTML page · ${name}` : t`HTML page`;
  return name ? t`Picture · ${name}` : t`Picture`;
}
