import { useLingui } from "@lingui/react/macro";
import type { RawBlockKind } from "./engine-schema";

/** Chip labels for kept-verbatim blocks; anchors are invisible and need none. */
export function useRawBlockLabels(): Partial<Record<RawBlockKind, string>> {
  const { t } = useLingui();
  return {
    html: t`HTML`,
    component: t`Component`,
    definition: t`Definition`,
    frontmatter: t`Frontmatter`,
    unsupported: t`Markdown source`,
  };
}
