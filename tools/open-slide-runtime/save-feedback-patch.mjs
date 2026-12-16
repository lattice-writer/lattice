// A save is only reported when every edit reached the file: the save bar and
// card wait for the providers, and each provider rejects when a write failed,
// so a failure is never announced as "Saved".

import { moduleFilePath, requireContract } from "./patch-contract.mjs";

export function transformOpenSlideSaveFeedback(source, id) {
  const modulePath = moduleFilePath(id);
  if (modulePath.endsWith("/@open-slide/core/src/app/components/inspector/save-bar.tsx")) {
    const swallowedFailure = `    // Each provider surfaces its own errors via toast; swallow here so
    // one failure doesn't reject the combined save.
    await Promise.all(tasks).catch(() => {});`;
    requireContract(source, [swallowedFailure], "combined save");
    return source.replace(swallowedFailure, `    // Each provider owns its detailed error toast, but the rejection must
    // reach SaveCard so a failed write is never announced as saved.
    await Promise.all(tasks);`);
  }
  if (modulePath.endsWith("/@open-slide/core/src/app/components/panel/save-card.tsx")) {
    const optimisticSave = `  const handleSave = async () => {
    await onSave();
    setJustSaved(true);
  };`;
    const cardRoot = `    <div
      {...dataAttrs}
      className={cn(`;
    requireContract(source, [optimisticSave, cardRoot], "save card");
    return source
      .replace(optimisticSave, `  const handleSave = async () => {
    try {
      await onSave();
      setJustSaved(true);
    } catch {
      // The provider already displayed the detailed failure. Keep the draft
      // dirty and avoid replacing that truthful state with a Saved message.
    }
  };`)
      .replace(cardRoot, `    <div
      {...dataAttrs}
      data-lattice-save-card=""
      className={cn(`);
  }
  if (modulePath.endsWith("/@open-slide/core/src/app/components/inspector/inspector-provider.tsx")) {
    const reportedPartialFailure = `      if (failures.length > 0) {
        commitFailureRef.current = \`\${t.inspector.saveFailed} \${failures.join('; ')}\`;
        toast.error(commitFailureRef.current);
      }`;
    requireContract(source, [reportedPartialFailure], "inspector partial-save");
    // A batch can return HTTP 200 while individual edits fail. Reject that
    // outcome too, so the save card keeps the remaining edits marked dirty.
    // The throw lands in the surrounding catch, which records the failure and
    // shows the one toast.
    return source.replace(
      reportedPartialFailure,
      "      if (failures.length > 0) throw new Error(failures.join('; '));",
    );
  }
  if (modulePath.endsWith("/@open-slide/core/src/app/components/style-panel/design-provider.tsx")) {
    const reportedDesignFailure = `  const commit = useCallback(async () => {
    await write();
  }, [write]);`;
    requireContract(source, [reportedDesignFailure], "design save");
    // write() has already shown the toast and resolves to the error text.
    return source.replace(reportedDesignFailure, `  const commit = useCallback(async () => {
    const error = await write();
    if (error) throw new Error(error);
  }, [write]);`);
  }
  return null;
}
