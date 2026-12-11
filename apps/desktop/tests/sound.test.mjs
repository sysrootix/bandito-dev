import assert from "node:assert/strict";
import test from "node:test";

test("typing preferences survive reload and are independent of click sounds", async (t) => {
  const values = new Map();
  const previous = Object.getOwnPropertyDescriptor(globalThis, "localStorage");
  t.after(() => {
    if (previous) Object.defineProperty(globalThis, "localStorage", previous);
    else delete globalThis.localStorage;
  });
  Object.defineProperty(globalThis, "localStorage", {
    configurable: true,
    value: {
      getItem: (key) => values.get(key) ?? null,
      setItem: (key, value) => values.set(key, value),
    },
  });
  const sound = await import("../src/lib/sound.ts?first");
  assert.equal(sound.getTypingEnabled(), true);
  assert.equal(sound.getTypingStyle(), "soft");
  sound.setSoundPack("off");
  sound.setTypingStyle("thock");
  sound.setTypingEnabled(false);
  const restored = await import("../src/lib/sound.ts?reload");
  assert.equal(restored.getSoundPack(), "off");
  assert.equal(restored.getTypingEnabled(), false);
  assert.equal(restored.getTypingStyle(), "thock");
});
