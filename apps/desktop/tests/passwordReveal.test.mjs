import assert from "node:assert/strict";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { Window } from "happy-dom";
import { createServer } from "vite";
import { act, createElement } from "react";

test("native focus transitions and selection changes protect the revealed entry", async (t) => {
  const window = new Window({
    settings: {
      disableCSSFileLoading: true,
      disableJavaScriptFileLoading: true,
    },
  });
  const { document } = window;
  Object.assign(globalThis, {
    window,
    document,
    IS_REACT_ACT_ENVIRONMENT: true,
  });
  document.documentElement.lang = "en";
  let focused = true;
  let hidden = false;
  document.hasFocus = () => focused;
  Object.defineProperty(document, "hidden", { get: () => hidden });
  const rows = ["Alpha", "Bravo"].map((title) => ({
    id: title,
    title,
    serviceUrl:
      title === "Alpha"
        ? "http://www.example.org/login?fixture=private"
        : "example.net/account",
    username: "",
    category: "website",
    hasTotp: true,
    allowAgents: false,
    updatedAt: "2025-01-01T12:00:00Z",
  }));
  let locked = true;
  let authorize;
  let bulkRequest;
  window.__TAURI_INTERNALS__ = {
    async invoke(command, args) {
      if (command === "get_password_totp") {
        const second = Math.floor(Date.now() / 1000);
        return {
          code: "012345",
          validUntil: second + 3,
          nextCode: "098765",
          nextValidUntil: second + 33,
          hideAt: second + 30,
        };
      }
      if (command === "bulk_update_passwords") {
        bulkRequest = args;
        return;
      }
      if (command === "password_lock") {
        locked = false;
        return;
      }
      if (command === "list_passwords") {
        if (locked) throw "PASSWORD_LOCKED";
        return rows;
      }
      assert.equal(command, "reveal_password");
      return new Promise((resolve) => {
        authorize = resolve;
      });
    },
  };
  const server = await createServer({
    root: fileURLToPath(new URL("../", import.meta.url)),
    server: { middlewareMode: true, hmr: false, watch: null },
  });
  t.after(() => server.close());
  t.after(() => window.happyDOM.abort());
  const { default: View } = await server.ssrLoadModule(
    "/src/components/PasswordsView.tsx",
  );
  const { createRoot } = await import("react-dom/client");
  const root = createRoot(
    document.body.appendChild(document.createElement("div")),
  );
  t.after(() => act(() => root.unmount()));
  await act(() => root.render(createElement(View)));
  assert.ok(document.querySelector(".vault-unlock input[type=password]"));
  assert.equal(document.querySelector(".pw-list-row"), null);
  await act(() => document.querySelector(".vault-unlock").dispatchEvent(
    new window.Event("submit", { bubbles: true, cancelable: true }),
  ));
  assert.equal(locked, false);
  const icons = [...document.querySelectorAll(".pw-list-row img")];
  assert.deepEqual(
    icons.map((img) => new URL(img.src).searchParams.get("domain")),
    ["www.example.org", "example.net"],
  );
  assert.ok(icons.every((img) => !img.src.includes("fixture")));
  await act(() => icons[0].dispatchEvent(new window.Event("error")));
  assert.equal(
    document.querySelector(".pw-list-row .pw-badge").textContent,
    "E",
  );
  const reveal = () =>
    act(() => document.querySelector('[aria-label="Show password"]').click());
  const blur = () => window.dispatchEvent(new window.Event("blur"));
  const visibility = () =>
    document.dispatchEvent(new window.Event("visibilitychange"));
  const text = () => document.body.textContent;
  t.mock.timers.enable({ apis: ["setTimeout", "setInterval", "Date"] });

  await reveal();
  focused = false;
  hidden = true;
  await act(() => {
    blur();
    visibility();
  });
  await act(() => authorize({ password: "fixture-alpha", notes: "" }));
  assert.doesNotMatch(text(), /fixture-alpha/);
  focused = true;
  hidden = false;
  await act(() => {
    visibility();
    t.mock.timers.tick(600);
  });
  assert.match(text(), /fixture-alpha/);

  await act(() => blur());
  assert.doesNotMatch(text(), /fixture-alpha/);
  await reveal();
  await act(() => authorize({ password: "fixture-alpha", notes: "" }));
  await act(() => {
    t.mock.timers.tick(599);
    blur();
  });
  assert.match(text(), /fixture-alpha/);
  await act(() => t.mock.timers.tick(1));
  hidden = true;
  await act(() => visibility());
  assert.doesNotMatch(text(), /fixture-alpha/);

  hidden = false;
  await reveal();
  await act(() =>
    [...document.querySelectorAll(".pw-list-row > button")][1].click(),
  );
  await act(() => authorize({ password: "fixture-stale", notes: "" }));
  await act(() => t.mock.timers.tick(600));
  assert.equal(document.querySelector(".pw-detail h2").textContent, "Bravo");
  assert.doesNotMatch(text(), /fixture-stale/);
  window.setInterval = globalThis.setInterval;
  window.clearInterval = globalThis.clearInterval;
  const button = (label) =>
    [...document.querySelectorAll("button")].find(
      (el) => el.textContent === label,
    );
  await act(() => button("Show code").click());
  assert.equal(document.querySelector(".pw-totp").textContent, "012345");
  await act(() => t.mock.timers.tick(3100));
  assert.equal(document.querySelector(".pw-totp").textContent, "098765");
  await act(() => t.mock.timers.tick(27000));
  assert.equal(document.querySelector(".pw-totp"), null);

  await act(() => document.querySelector(".pw-select-all input").click());
  await act(() =>
    document.querySelector('[aria-label="Delete selected"]').click(),
  );
  assert.equal(bulkRequest, undefined);
  await act(() => button("Cancel").click());
  assert.equal(bulkRequest, undefined);
  await act(() => button("Deny agents").click());
  assert.deepEqual(bulkRequest, {
    ids: ["Alpha", "Bravo"],
    action: "deny_agents",
  });
});
