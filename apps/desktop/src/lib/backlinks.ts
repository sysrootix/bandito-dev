import type { Note } from "./model";

export const titleKey = (title: string) =>
  title.trim().normalize("NFC").toLowerCase();

export function wikiLinks(markdown: string) {
  const titles = new Set<string>();
  const plain = markdown.replace(
    /^```[^]*?^```.*$|^~~~[^]*?^~~~.*$|`[^`\n]*`/gm,
    "",
  );
  for (const match of plain.matchAll(/(?<![\\!])\[\[([^\[\]\r\n]+)\]\]/gu)) {
    const title = titleKey(match[1].split("|")[0]);
    if (title) titles.add(title);
  }
  return [...titles];
}

export function outbound(notes: Note[], id: string, body: string) {
  const links = new Set(wikiLinks(body));
  return links.size
    ? notes.filter((n) => n.id !== id && links.has(titleKey(n.title)))
    : [];
}

export function backlinks(notes: Note[], current: Note) {
  const key = titleKey(current.title);
  return notes.filter(
    (n) =>
      n.id !== current.id &&
      n.body.includes("[[") &&
      wikiLinks(n.body).includes(key),
  );
}

// Run directly with node --experimental-strip-types --test src/lib/backlinks.ts
if ((import.meta as ImportMeta & { main?: boolean }).main) {
  const links = wikiLinks(
    "[[ Чай ]] [[чай]] [[Tea|cup]] [[ ]] [[日本語]] `[[code]]` ![[file]] \\[[skip]] [[bad\nlink]]",
  );
  if (
    links.join() !== "чай,tea,日本語" ||
    wikiLinks("```\n[[hidden]]\n```").length
  )
    throw Error("Wiki syntax");
  const a = { id: "a", title: "Tea", body: "[[Tea]] [[Чай]]" } as Note;
  const b = { id: "b", title: "Чай", body: "[[tea]]" } as Note;
  const incoming = backlinks([a, b], a);
  const outgoing = outbound([a, b], a.id, a.body);
  if (
    incoming.length !== 1 ||
    incoming[0] !== b ||
    outgoing.length !== 1 ||
    outgoing[0] !== b
  )
    throw Error("Backlinks");
}
