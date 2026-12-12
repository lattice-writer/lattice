import { expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { openMarkdown, serializeMarkdown } from "./markdown-document";

// The captain's list (two items, an empty "  -" line between them), verbatim.
const CAPTAIN = [
  "- **中心化编排 RL（PARL）**：[*Kimi K2.5*](https://arxiv.org/abs/2602.02276) 训练可学习 Orchestrator，优化对象从总步数改为并行关键路径长度 **Critical Steps**；在训练早期引入实例化奖励 $r_{\\text{parallel}}$（破除串行坍缩）和子任务完成率奖励 $r_{\\text{finish}}$（抑制为刷并行度而滥开无用子 Agent 的伪并行），并随训练退火至纯任务绩效 $r_{\\text{perf}}$，最终实现动态调度多达 100 个并发子 Agent、端到端提速 **4.5×**。",
  "  -",
  "- **去中心化群体 RL（RLCR）**：[Hugging Face 的 *Swarms, Flocks, Gangs*](https://huggingface.co/blog/training-swarms) 用群体集体奖励（RLCR）+ 异步 GRPO + 延迟/时间预算限制训练 4 个共享小模型（Qwen3-0.6B），团队任务成功率从 **\\~6.6%** 跃升至 **>82%**，且自发涌现出极省 token 的精简通信协议。 ",
  "",
].join("\n");
const schema = engineSchema();
const kinds = (text: string) => {
  const opened = openMarkdown(text, schema);
  if ("unavailable" in opened) throw new Error(opened.unavailable);
  return opened.doc.children.map((n) => (n.type.name === "latticeRawBlock" ? `raw:${n.attrs.kind}` : n.type.name));
};

it("opens the captain's list as a list", () => {
  expect(kinds(CAPTAIN)).toEqual(["bulletList"]);
});

it("reads back the list the editor writes after an empty nested item", () => {
  const opened = openMarkdown("- first item\n  - x\n- second\n", schema);
  if ("unavailable" in opened) throw new Error();
  let at = -1;
  opened.doc.descendants((node, pos) => { if (node.isText && node.text === "x") at = pos; });
  const written = serializeMarkdown(opened.doc.replace(at, at + 1, opened.doc.slice(0, 0)), opened.baseline).text;
  expect(written).toBe("- first item\n  -\n- second\n");
  expect(kinds(written)).toEqual(["bulletList"]);
});
