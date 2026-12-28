/**
 * What a citation card asks of the owner:
 *   md:open-citation { key }   Open paper, as the LaTeX editor's card opens it
 *   md:goto-citation { key }   Go to entry, in the primary bibliography
 */
import { host } from "../shared/host";

export const citationActions = {
  onOpenCitation: (key: string) => host().post("md:open-citation", { key }),
  onGotoCitationEntry: (key: string) => host().post("md:goto-citation", { key }),
};
