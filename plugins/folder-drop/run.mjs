import { readdir, readFile } from "node:fs/promises";
import { basename, extname, join } from "node:path";

function item(name, body) {
  const title = body.match(/^#\s+(.+)$/m)?.[1].trim() || basename(name, extname(name));
  const tasks = Array.from(body.matchAll(/^\s*[-*+]\s+\[ \]\s+(.+)$/gm), m => m[1].trim());
  return { topic_id: "today", title, body, source_label: "Folder Drop", tasks };
}

async function scan(path) {
  const entries = await readdir(path, { withFileTypes: true });
  const names = entries.filter(entry => entry.isFile() && /\.(txt|md)$/i.test(entry.name))
    .map(entry => entry.name).sort();
  const items = [];
  for (const name of names) {
    items.push(item(name, await readFile(join(path, name), "utf8")));
  }
  return items;
}

try {
  const [path, ...extra] = process.argv.slice(2);
  if (!path || extra.length) throw new Error("Usage: node run.mjs <directory|--demo>");
  const items = path === "--demo"
    ? [item("ideas.md", "# Reading group\n- [ ] Choose next month's book")]
    : await scan(path);
  console.log(JSON.stringify({ plugin_id: "folder-drop", items }));
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
