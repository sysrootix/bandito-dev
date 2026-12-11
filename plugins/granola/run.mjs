import { readFile } from "node:fs/promises";
import { basename, extname } from "node:path";

function markdownTasks(body) {
  const tasks = [];
  let actionDepth = 0;
  for (const line of body.split(/\r?\n/)) {
    const heading = /^(#{1,6})\s+(.+?)\s*$/.exec(line);
    if (heading) {
      if (heading[1].length <= actionDepth) actionDepth = 0;
      if (/^(action items|next steps|tasks):?$/i.test(heading[2])) actionDepth = heading[1].length;
      continue;
    }
    const bullet = /^\s*(?:[-*+]|\d+\.)\s+(.+?)\s*$/.exec(line)?.[1];
    if (!bullet || /^\[x\]/i.test(bullet)) continue;
    if (/^\[ \]\s+/.test(bullet)) tasks.push(bullet.slice(3).trim());
    else if (actionDepth) tasks.push(bullet);
  }
  return tasks;
}

function meeting(record, fallback) {
  if (!record || typeof record !== "object" || Array.isArray(record)) throw new Error("Expected a meeting object");
  const body = [record.notes_markdown, record.notes_plain, record.summary_markdown, record.body, record.notes, record.summary, record.content]
    .find(value => typeof value === "string" && value.trim());
  const tasks = [];
  for (const list of [record.action_items, record.tasks]) {
    if (list === undefined) continue;
    if (!Array.isArray(list)) throw new Error("Expected a task list");
    for (const task of list) {
      if (task?.done === true || task?.completed === true) continue;
      const text = typeof task === "string" ? task : task?.text;
      if (typeof text !== "string") throw new Error("Expected task text");
      if (text.trim()) tasks.push(text.trim());
    }
  }
  if (!body && !tasks.length) throw new Error("Meeting has no supported note text or open tasks");
  const title = typeof record.title === "string" && record.title.trim()
    ? record.title.trim() : body?.match(/^#\s+(.+)$/m)?.[1].trim() || fallback;
  return { topic_id: "calls", title, body: body ?? "", source_label: "Granola",
    tasks: [...new Set([...tasks, ...markdownTasks(body ?? "")])] };
}

async function load(path) {
  if (path === "--demo") {
    return [meeting({ title: "Workshop planning", notes_markdown: "## Next steps\n- Book the room" }, "Workshop")];
  }
  const ext = extname(path).toLowerCase();
  const fallback = basename(path, extname(path));
  const raw = await readFile(path, "utf8");
  if ([".md", ".markdown"].includes(ext)) return [meeting({ body: raw }, fallback)];
  if (ext !== ".json") throw new Error("Expected a .json, .md or .markdown export");
  const data = JSON.parse(raw);
  const records = Array.isArray(data) ? data : data?.meetings ?? data?.documents ?? [data];
  if (!Array.isArray(records)) throw new Error("Expected a list of meetings");
  return records.map(record => meeting(record, fallback));
}

try {
  const [path, ...extra] = process.argv.slice(2);
  if (!path || extra.length) throw new Error("Usage: node run.mjs <export-file|--demo>");
  console.log(JSON.stringify({ plugin_id: "granola", items: await load(path) }));
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
