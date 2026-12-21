// The comment layer's patches: a failed delete carries the server's
// explanation into the toast, and the hint row is made room for. Split out of
// server.mjs, which stages the runtime.

import { moduleFilePath, requireContract } from "./patch-contract.mjs";

export function transformOpenSlideComments(source, id) {
  const modulePath = moduleFilePath(id);
  if (modulePath.endsWith("/@open-slide/core/src/app/lib/inspector/use-comments.ts")) {
    const silentRemove = `      const res = await fetch(\`/__comments/\${id}?slideId=\${encodeURIComponent(slideId)}\`, {
        method: 'DELETE',
      });
      if (!res.ok) throw new Error(\`DELETE /__comments/\${id} → \${res.status}\`);
      await refetch();`;
    requireContract(source, [silentRemove], "comment removal");
    // The comment layer toasts a failed delete, but upstream only reports the
    // HTTP status. Carry the server's explanation (such as a read-only
    // project) into that toast; the pin and its open editor stay in place.
    return source.replace(silentRemove, `      const res = await fetch(\`/__comments/\${id}?slideId=\${encodeURIComponent(slideId)}\`, {
        method: 'DELETE',
      });
      if (!res.ok) {
        const body = (await res.json().catch(() => ({}))) as { error?: string };
        throw new Error(body.error ?? \`DELETE /__comments/\${id} → \${res.status}\`);
      }
      await refetch();`);
  }

  if (modulePath.endsWith("/@open-slide/core/src/app/components/inspector/comment-layer.tsx")) {
    const hintRow = '<div className="absolute inset-x-0 bottom-3 flex justify-center">';
    const hintText = "'col-start-1 row-start-1 w-max whitespace-nowrap',";
    const previewCard = '"island-arrive pointer-events-none absolute w-72 origin-top-left';
    const card = "'island-arrive pointer-events-auto absolute w-72 origin-top-left";
    requireContract(source, [hintRow, hintText, previewCard, card], "comment layer");
    // The hint pill never wraps upstream, which clips the longer Lattice copy
    // (agent-chat.mjs puts an Apply button in it) in a narrow editor pane:
    // bound each line by the hint row's width instead, which unlike the
    // pill's own animated width does not depend on the text being measured. The 288 px cards likewise overrun a
    // pane narrower than that and hide their send button; the layer places
    // them by their measured size, so capping the width keeps them inside.
    return source
      .replace(hintRow, '<div className="@container absolute inset-x-0 bottom-3 flex justify-center">')
      .replace(hintText, "'col-start-1 row-start-1 w-max max-w-[calc(100cqw-2rem-26px)] whitespace-normal',")
      .replace(previewCard, `${previewCard.slice(0, -"origin-top-left".length)}max-w-[calc(100%-1rem)] origin-top-left`)
      .replace(card, `${card.slice(0, -"origin-top-left".length)}max-w-[calc(100%-1rem)] origin-top-left`);
  }

  return null;
}
