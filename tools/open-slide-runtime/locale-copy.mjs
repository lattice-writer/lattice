// Open Slide's copy that names its own agent or dev server, reworded for the
// Lattice AI panel and the runtime Lattice supervises. The toolbar's
// disconnected-agent warning is Lattice's own and carries its copy
// (toolbar-patch.mjs); upstream no longer has that string.
import { moduleFilePath, replaceRequired } from "./patch-contract.mjs";

export function transformOpenSlideConnectionCopy(source, id) {
  const modulePath = moduleFilePath(id);
  const replacements = modulePath.endsWith("/@open-slide/core/src/locale/en.ts")
    ? [
        [
          "noThemesHintPrefix: 'Run '",
          "noThemesHintPrefix: 'Ask Lattice AI to create one, or enter '",
        ],
        [
          "noThemesHintSuffix: ' to author one — a markdown file under themes/ plus a sibling demo slide.'",
          "noThemesHintSuffix: ' in the AI composer and choose Create Theme from the slash menu.'",
        ],
        [
          "noDemoHintPrefix: 'Re-run '",
          "noDemoHintPrefix: 'Ask Lattice AI to regenerate it, or enter '",
        ],
        [
          "noDemoHintSuffix: ' for this theme to generate a preview slide.'",
          "noDemoHintSuffix: ' in the AI composer and choose Create Theme from the slash menu.'",
        ],
        ["openTitle: 'Open the agent panel'", "openTitle: 'Ask Lattice AI'"],
      ]
    : modulePath.endsWith("/@open-slide/core/src/locale/zh-cn.ts")
      ? [
          [
            "noThemesHintPrefix: '运行 '",
            "noThemesHintPrefix: '让 Lattice AI 为你创建主题，或在 AI 输入框中输入 '",
          ],
          [
            "noThemesHintSuffix: ' 来创建一个 — 一个位于 themes/ 的 markdown 文件，加上同名的 demo slide。'",
            "noThemesHintSuffix: '，并从斜杠菜单中选择“创建主题”。'",
          ],
          [
            "noDemoHintPrefix: '对此主题重新运行 '",
            "noDemoHintPrefix: '让 Lattice AI 重新生成预览，或在 AI 输入框中输入 '",
          ],
          [
            "noDemoHintSuffix: ' 即可生成预览用的 slide。'",
            "noDemoHintSuffix: '，并从斜杠菜单中选择“创建主题”。'",
          ],
          ["openTitle: '打开 agent 面板'", "openTitle: '询问 Lattice AI'"],
        ]
      : null;
  if (!replacements) return null;
  let transformed = source;
  for (const [before, after] of replacements) {
    transformed = replaceRequired(transformed, before, after, "locale copy");
  }
  return transformed;
}
