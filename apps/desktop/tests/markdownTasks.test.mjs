import assert from "node:assert/strict";
import test from "node:test";
import { marked } from "marked";
import {
  appendMarkdownTask,
  lexNote,
  toggleMarkdownTask,
} from "../src/lib/markdownTasks.ts";

test("each task edits only its source marker, even in a nested list on the same line", () => {
  const body = [
    '[ref]: /doc "title',
    "- [ ] same",
    '"',
    "",
    "```md",
    "- [ ] same",
    "```",
    "",
    "- [ ] same",
    "* [x] same ✅ 2026-10-03",
    "> - [ ] - [X] same",
    "",
    "- [ ]",
    "  * [ ]\tinside",
    "",
  ].join("\r\n");
  const { tokens, positions } = lexNote(body);
  const tasks = [];
  marked.walkTokens(tokens, (t) => {
    if (t.type === "list_item" && t.task) tasks.push(positions.get(t));
  });
  const expected = [
    [8, 3],
    [9, 3],
    [10, 5],
    [10, 11],
    [12, 3],
    [13, 5],
  ];
  assert.deepEqual(
    tasks,
    expected.map(([line, column]) => ({ line, column })),
  );
  for (const { line, column } of tasks) {
    const lines = body.split("\r\n");
    const checked = lines[line][column] === " ";
    lines[line] =
      lines[line].slice(0, column) +
      (checked ? "x" : " ") +
      lines[line].slice(column + 1);
    assert.equal(
      toggleMarkdownTask(body, line, checked, column),
      lines.join("\r\n"),
    );
  }
});

test("appending preserves existing text and line endings", () => {
  assert.equal(appendMarkdownTask("", " первый "), "- [ ] первый\n");
  assert.equal(
    appendMarkdownTask("a\r\nb  ", "next"),
    "a\r\nb  \r\n- [ ] next\r\n",
  );
});
