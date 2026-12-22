// Open Slide keeps assets per slide; Lattice's decks share the project's assets folder.

import { moduleFilePath, replaceRequired } from "./patch-contract.mjs";

export function transformOpenSlideAssets(source, id) {
  const modulePath = moduleFilePath(id);
  let transformed = source;
  const replace = (before, after) => {
    transformed = replaceRequired(transformed, before, after, "project asset");
  };

  if (modulePath.endsWith("/@open-slide/core/src/app/lib/assets.ts")) {
    replace(
      `  unused: boolean;
};`,
      `  unused: boolean;
  usedInPresentation?: boolean;
};`,
    );
    replace(
      `export type UploadOptions = { overwrite?: boolean };

export async function listAssets(slideId: string): Promise<AssetEntry[]> {
  const res = await fetch(\`/__assets/\${slideId}\`);
  if (!res.ok) throw new Error(\`GET /__assets/\${slideId} \${res.status}\`);
  const data = (await res.json()) as { assets?: AssetEntry[] };
  return data.assets ?? [];
}`,
      `export type UploadOptions = { overwrite?: boolean };

export async function listAssets(slideId: string): Promise<AssetEntry[]> {
  const res = await fetch(\`/__assets/\${GLOBAL_ASSET_SCOPE}\`);
  if (!res.ok) throw new Error(\`GET /__assets/\${GLOBAL_ASSET_SCOPE} \${res.status}\`);
  const data = (await res.json()) as { assets?: AssetEntry[] };
  const assets = data.assets ?? [];
  if (slideId === GLOBAL_ASSET_SCOPE) return assets;

  const usageRes = await fetch(
    \`/__lattice/assets-used?slideId=\${encodeURIComponent(slideId)}\`,
  );
  if (!usageRes.ok) {
    throw new Error(\`GET /__lattice/assets-used \${usageRes.status}\`);
  }
  const usageData = (await usageRes.json()) as { names?: string[] };
  const used = new Set(usageData.names ?? []);
  return assets.map((asset) => ({
    ...asset,
    usedInPresentation: used.has(asset.name),
  }));
}`,
    );
    replace(
      `async function renameAsset(slideId: string, from: string, to: string): Promise<Response> {
  return fetch(\`/__assets/\${slideId}/\${encodeURIComponent(from)}\`, {
    method: 'PATCH',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ name: to }),
  });
}`,
      `async function renameAsset(_slideId: string, from: string, to: string): Promise<Response> {
  return fetch('/__lattice/rename-asset', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ from, to }),
  });
}`,
    );
    const scopedUrl = "/__assets/${slideId}/";
    if (!transformed.includes(scopedUrl)) {
      throw new Error("Open Slide's project asset routes changed");
    }
    transformed = transformed.replaceAll(scopedUrl, "/__assets/${GLOBAL_ASSET_SCOPE}/");
    replace("const list = await listAssets(slideId);", "const list = await listAssets(GLOBAL_ASSET_SCOPE);");
    replace(
      "if (!data || data.slideId === slideId) {",
      "if (!data || data.slideId === GLOBAL_ASSET_SCOPE || data.slideId === slideId) {",
    );
    return transformed;
  }

  if (modulePath.endsWith("/@open-slide/core/src/app/components/asset-view.tsx")) {
    replace(
      `  const t = useLocale();

  const deferredQuery = useDeferredValue(query);`,
      `  const t = useLocale();
  const scopedAssets = useMemo(
    () => (scope === 'slide' ? assets.filter((asset) => asset.usedInPresentation) : assets),
    [assets, scope],
  );

  const deferredQuery = useDeferredValue(query);`,
    );
    replace("filterAssets(assets, {", "filterAssets(scopedAssets, {");
    replace(
      "[assets, deferredQuery, sort.direction, sort.key, typeFilter, usageFilter],",
      "[deferredQuery, scope, scopedAssets, sort.direction, sort.key, typeFilter, usageFilter],",
    );
    replace(
      "else toast.success(format(t.asset.toastUploadedAs, { name: next.name }));",
      `else {
        toast.success(format(t.asset.toastUploadedAs, { name: next.name }));
        if (!lockedToGlobal) setScope('global');
      }`,
    );
    replace(
      "else toast.success(format(t.asset.toastUploaded, { name: file.name }));",
      `else {
      toast.success(format(t.asset.toastUploaded, { name: file.name }));
      if (!lockedToGlobal) setScope('global');
    }`,
    );
    replace(
      "{scope === 'global' ? 'assets/' : `slides/${slideId}/assets/`}",
      "assets/",
    );
    replace(
      "{format(assets.length === 1 ? t.asset.fileCount.one : t.asset.fileCount.other, {",
      "{format(scopedAssets.length === 1 ? t.asset.fileCount.one : t.asset.fileCount.other, {",
    );
    replace(
      "count: pad2(assets.length),",
      "count: pad2(scopedAssets.length),",
    );
    replace("        ) : assets.length === 0 ? (", "        ) : scopedAssets.length === 0 ? (");
    replace(
      `            const assetPath =
              scope === 'global' ? \`@assets/\${target.name}\` : \`./assets/\${target.name}\`;`,
      "            const assetPath = `@assets/${target.name}`;",
    );
    replace(
      "const importPath = scope === 'global' ? `@assets/${asset.name}` : `./assets/${asset.name}`;",
      "const importPath = `@assets/${asset.name}`;",
    );
    return transformed;
  }

  if (modulePath.endsWith("/@open-slide/core/src/app/components/inspector/asset-picker-dialog.tsx")) {
    replace(
      "const images = assets.filter((a) => a.mime.startsWith('image/'));",
      `const images = assets.filter(
    (asset) => asset.mime.startsWith('image/') && (scope === 'global' || asset.usedInPresentation),
  );`,
    );
    replace(
      "const path = scope === 'global' ? 'assets/' : `slides/${slideId}/assets/`;",
      "const path = 'assets/';",
    );
    replace("onPick(entry, scope);", "onPick(entry, 'global');");
    replace("onClick={() => onPick(asset, scope)}", "onClick={() => onPick(asset, 'global')}");
    return transformed;
  }

  if (modulePath.endsWith("/@open-slide/core/src/app/components/image-placeholder.tsx")) {
    replace(
      "ops: [{ kind: 'replace-placeholder-with-image', assetPath: `./assets/${entry.name}` }],",
      "ops: [{ kind: 'replace-placeholder-with-image', assetPath: `@assets/${entry.name}` }],",
    );
    return transformed;
  }

  const localeReplacements = modulePath.endsWith("/@open-slide/core/src/locale/en.ts")
    ? [
        ["sectionAria: 'Slide assets'", "sectionAria: 'Presentation assets'"],
        ["scopeSlide: 'This slide'", "scopeSlide: 'This presentation'"],
        [
          "deleteAssetDescription: 'Delete {name}? Imports referencing this file in the slide will break.'",
          "deleteAssetDescription: 'Delete {name} from the project assets folder? This cannot be undone.'",
        ],
      ]
    : modulePath.endsWith("/@open-slide/core/src/locale/zh-cn.ts")
      ? [
          ["sectionAria: '幻灯片素材'", "sectionAria: '演示文稿素材'"],
          ["scopeSlide: '当前幻灯片'", "scopeSlide: '当前演示文稿'"],
          [
            "deleteAssetDescription: '要删除 {name} 吗?幻灯片中引用此文件的导入将失效。'",
            "deleteAssetDescription: '要从项目 assets 文件夹中删除 {name} 吗？此操作无法撤销。'",
          ],
        ]
      : null;
  if (!localeReplacements) return null;
  for (const [before, after] of localeReplacements) replace(before, after);
  return transformed;
}
