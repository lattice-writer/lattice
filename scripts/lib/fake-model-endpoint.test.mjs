// Intent (LATT-286 windows-agent): the installed-app check runs a whole Agent
// turn against this endpoint, so its two-step script must hold: a `write` tool
// call first, a closing sentence after the tool's result.
import { afterEach, describe, expect, it } from "vitest";
import { FAKE_REPLY, startFakeModelEndpoint } from "./fake-model-endpoint.mjs";

let endpoint;
afterEach(async () => { await endpoint?.close(); });

const events = (text) => text.split("\n\n").filter((part) => part.startsWith("data: ") && !part.includes("[DONE]"))
  .map((part) => JSON.parse(part.slice(6)));
const ask = async (messages) => {
  const response = await fetch(`${endpoint.baseUrl}/chat/completions`, {
    method: "POST", headers: { "content-type": "application/json" },
    body: JSON.stringify({ model: "m", stream: true, messages, tools: [{ type: "function", function: { name: "write" } }] }),
  });
  return events(await response.text());
};

describe("fake model endpoint", () => {
  it("answers a first request with a write call carrying the scripted file and content", async () => {
    endpoint = await startFakeModelEndpoint({ file: "refs.bib", content: "@misc{a}\n" });
    const chunks = await ask([{ role: "user", content: "fix" }]);
    const call = chunks[0].choices[0].delta.tool_calls[0];
    expect(call.function.name).toBe("write");
    expect(JSON.parse(call.function.arguments)).toEqual({ path: "refs.bib", content: "@misc{a}\n" });
    expect(chunks[1].choices[0].finish_reason).toBe("tool_calls");
    expect(endpoint.requests[0].tools).toEqual(["write"]);
  });

  it("closes with text once a tool result arrived", async () => {
    endpoint = await startFakeModelEndpoint({ file: "refs.bib", content: "x" });
    const chunks = await ask([{ role: "user", content: "fix" }, { role: "tool", content: "ok", tool_call_id: "c" }]);
    expect(chunks[0].choices[0].delta.content).toBe(FAKE_REPLY);
    expect(chunks[1].choices[0].finish_reason).toBe("stop");
  });
});
