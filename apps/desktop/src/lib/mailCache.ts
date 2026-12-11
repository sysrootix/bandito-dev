import type { GoogleAccount, MailPage, MailSummary, MailThread } from "./mail";

const prefix = "bandito.mail.v1.";
let scopedKey: (key: string) => string | null = (key) =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window ? null : key;

export function configureMailStorage(resolveKey: typeof scopedKey) {
  scopedKey = resolveKey;
}

const pageLimit = 200;
const pageKey = (account: string, query: string) =>
  JSON.stringify([account || "all", query]);
export const messageKey = (m: Pick<MailSummary, "accountId" | "id">) =>
  JSON.stringify([m.accountId, m.id]);

// Hydrate lists and bodies independently so opening the inbox never parses bodies.
function bucket<T>(name: string, limit: number) {
  let storageKey: string | null | undefined;
  let entries: Map<string, T> | undefined;
  function values() {
    const key = scopedKey(prefix + name);
    if (!entries || key !== storageKey) {
      storageKey = key;
      try {
        entries = key
          ? new Map(JSON.parse(localStorage.getItem(key) ?? "[]"))
          : new Map();
      } catch {
        entries = new Map();
      }
    }
    return entries;
  }
  function put(key: string, value: T) {
    const map = values();
    map.delete(key);
    map.set(key, value);
    if (map.size > limit) map.delete(map.keys().next().value!);
  }
  function persist(clearStale = false) {
    const map = values();
    let rows = [...map];
    if (!storageKey) return;
    while (rows.length) {
      try {
        localStorage.setItem(storageKey, JSON.stringify(rows));
        return;
      } catch {
        // Storage can be full or unavailable. Keep the complete in-memory cache.
        rows = rows.slice(Math.ceil(rows.length / 2));
      }
    }
    if (map.size && !clearStale) return;
    try {
      localStorage.removeItem(storageKey);
    } catch {
      /* Storage is unavailable. */
    }
  }
  return { values, put, persist };
}

const pages = bucket<MailPage>("pages", 48);
const bodies = bucket<MailThread>("bodies", 80);
const accounts = bucket<{ items: GoogleAccount[]; stale: boolean }>(
  "accounts",
  1,
);

export function mergeMailMessages(
  previous: MailSummary[],
  fresh: MailSummary[],
) {
  const rows = new Map(previous.map((m) => [messageKey(m), m]));
  for (const m of fresh) rows.set(messageKey(m), m);
  return [...rows.values()].sort(
    (a, b) => b.date - a.date || messageKey(a).localeCompare(messageKey(b)),
  );
}

export function getCachedMailPage(account: string, query: string) {
  return pages.values().get(pageKey(account, query)) ?? null;
}

export function cacheMailPage(account: string, query: string, page: MailPage) {
  function store(key: string, rows: MailSummary[]) {
    const previous = getCachedMailPage(key, query);
    const primary = (account || "all") === key;
    const messages = mergeMailMessages(previous?.messages ?? [], rows);
    pages.put(pageKey(key, query), {
      ...(primary ? page : (previous ?? { errors: [], nextPageTokens: {} })),
      messages: messages.slice(0, pageLimit),
    });
    return messages;
  }

  // Seed the opposite filter on first visit, preserving each filter's own cursor.
  if (!account || account === "all") {
    const grouped = new Map<string, MailSummary[]>();
    for (const message of page.messages) {
      const group = grouped.get(message.accountId) ?? [];
      group.push(message);
      grouped.set(message.accountId, group);
    }
    for (const [id, rows] of grouped) store(id, rows);
  } else {
    store("all", page.messages);
  }
  const messages = store(account || "all", page.messages);
  pages.persist();
  return { ...page, messages };
}

export function getCachedMailBody(account: string, id: string) {
  return bodies.values().get(messageKey({ accountId: account, id })) ?? null;
}

export function cacheMailBody(account: string, id: string, thread: MailThread) {
  bodies.put(messageKey({ accountId: account, id }), thread);
  bodies.persist();
}

export function markCachedMailRead(account: string, id: string) {
  let changed = false;
  for (const [key, page] of pages.values()) {
    if (
      !page.messages.some(
        (m) => m.id === id && m.accountId === account && m.unread,
      )
    )
      continue;
    pages.values().set(key, {
      ...page,
      messages: page.messages.map((m) =>
        m.id === id && m.accountId === account ? { ...m, unread: false } : m,
      ),
    });
    changed = true;
  }
  if (changed) pages.persist();
}

export function getCachedMailAccounts() {
  const snapshot = accounts.values().get("gmail");
  return snapshot && !snapshot.stale ? snapshot.items : null;
}

export function cacheMailAccounts(fresh: GoogleAccount[]) {
  const allowed = new Set(fresh.map((a) => a.id));
  const previous = accounts.values().get("gmail")?.items;
  if (!previous || previous.some((a) => !allowed.has(a.id))) {
    for (const [key, page] of pages.values()) {
      const [account] = JSON.parse(key);
      if (!allowed.size || (account !== "all" && !allowed.has(account))) {
        pages.values().delete(key);
        continue;
      }
      if (account !== "all") continue;
      pages.values().set(key, {
        messages: page.messages.filter((m) => allowed.has(m.accountId)),
        errors: page.errors.filter((e) => allowed.has(e.accountId)),
        nextPageTokens: Object.fromEntries(
          Object.entries(page.nextPageTokens).filter(([id]) => allowed.has(id)),
        ),
      });
    }
    for (const [key, thread] of bodies.values()) {
      if (!allowed.has(thread.accountId)) bodies.values().delete(key);
    }
    pages.persist(true);
    bodies.persist(true);
  }
  accounts.put("gmail", { items: fresh, stale: false });
  accounts.persist(true);
}

// Connections can disconnect Gmail while the mail screen is unmounted.
if (typeof window !== "undefined") {
  window.addEventListener("google-accounts-changed", () => {
    const snapshot = accounts.values().get("gmail");
    if (snapshot) {
      accounts.put("gmail", { ...snapshot, stale: true });
      accounts.persist(true);
    }
  });
}
