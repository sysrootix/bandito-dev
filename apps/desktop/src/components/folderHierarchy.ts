import { brainFolders, type Topic } from "../lib/model";

export function folderHierarchy(topics: Topic[]) {
  const byId = new Map(topics.map((topic) => [topic.id, topic]));
  const parents = new Map<string, Topic>();
  for (const topic of topics) {
    const parent = topic.parent_id && byId.get(topic.parent_id);
    if (parent) parents.set(topic.id, parent);
  }

  // A manually edited parent link must not hide a whole branch from the sidebar.
  const checked = new Set<string>();
  for (const topic of topics) {
    const path = new Set<string>();
    let node: Topic | undefined = topic;
    while (node && !checked.has(node.id)) {
      checked.add(node.id);
      path.add(node.id);
      const parent = parents.get(node.id);
      if (parent && path.has(parent.id)) parents.delete(node.id);
      node = parent;
    }
  }

  const groups = new Map<string, Topic[]>();
  const children = new Map<string, Topic[]>();
  for (const topic of topics) {
    const parent = parents.get(topic.id);
    const siblings = parent ? children : groups;
    const key = parent?.id ?? topic.group;
    if (!siblings.has(key)) siblings.set(key, []);
    siblings.get(key)!.push(topic);
  }

  const presetOrder = new Map<string, number>(
    brainFolders.map(([id], index) => [id, index]),
  );
  groups
    .get("Второй мозг")
    ?.sort(
      (a, b) =>
        (presetOrder.get(a.id) ?? brainFolders.length) -
        (presetOrder.get(b.id) ?? brainFolders.length),
    );

  function ancestors(id: string) {
    const path: Topic[] = [];
    let parent = parents.get(id);
    while (parent) {
      path.push(parent);
      parent = parents.get(parent.id);
    }
    return path.reverse();
  }

  return { groups, children, ancestors };
}

export type FolderHierarchy = ReturnType<typeof folderHierarchy>;
