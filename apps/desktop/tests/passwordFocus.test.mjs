import assert from "node:assert/strict";
import test from "node:test";
import { createPasswordFocusGuard } from "../src/components/passwordFocus.ts";

test("native blur is ignored before IPC settles and for another 600 ms", (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const guard = createPasswordFocusGuard();
  const finish = guard.begin();
  assert.ok(guard.active);
  t.mock.timers.tick(1500);
  assert.ok(guard.active);
  let checkedFocus = false;
  finish(() => {
    checkedFocus = true;
  });
  t.mock.timers.tick(599);
  assert.ok(guard.active);
  t.mock.timers.tick(1);
  assert.equal(guard.active, false);
  assert.ok(checkedFocus);
});

test("changing entries cancels pending authorization and grace callbacks", (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const guard = createPasswordFocusGuard();
  const stale = guard.begin();
  const current = guard.begin();
  stale(() => assert.fail("stale callback"));
  current(() => assert.fail("entry changed"));
  guard.reset();
  t.mock.timers.tick(1000);
  assert.equal(guard.active, false);
});
