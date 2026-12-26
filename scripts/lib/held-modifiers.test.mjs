// @vitest-environment node
//
// A leaked modifier stops the e2e with an environment error naming the key.
import { describe, expect, it } from "vitest";

import { heldModifierRefusal } from "./held-modifiers.mjs";

const reading = (flags, keys) => () => `${JSON.stringify({ flags, keys })}\n`;

describe("heldModifierRefusal", () => {
  it("names each key down", () => {
    // Read on a Mac whose session a script had left with both keys down.
    expect(heldModifierRefusal("e2e", reading(0x200a0000, [56, 58]), "darwin")).toContain(
      "holds left Shift and left Option down",
    );
  });

  it("names a modifier whose flag is set with no key down", () => {
    expect(heldModifierRefusal("e2e", reading(0x100000, []), "darwin")).toContain("holds Command down");
  });

  it("lets a run start when nothing is held", () => {
    expect(heldModifierRefusal("e2e", reading(0x20000000, []), "darwin")).toBeNull();
  });
});
