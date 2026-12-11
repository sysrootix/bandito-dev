import { readFile } from "node:fs/promises";
import { basename } from "node:path";

const manifest = JSON.parse(await readFile(new URL("./plugin.json", import.meta.url), "utf8"));

async function load(input) {
  if (input === "--demo") {
    return { title: "Workshop notes", body: "Bring two sketches to the workshop." };
  }
  return { title: basename(input), body: await readFile(input, "utf8") };
}

try {
  const [input, ...extra] = process.argv.slice(2);
  if (!input || extra.length) throw new Error("Usage: node run.mjs <text-file|--demo>");
  const { title, body } = await load(input);
  const item = { topic_id: "calls", title, body, source_label: manifest.name, tasks: [] };
  console.log(JSON.stringify({ plugin_id: manifest.id, items: [item] }));
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
