# Granola meeting import

Export meeting notes locally, then run one of these commands with Node.js 18 or newer:

```sh
node plugins/granola/run.mjs --demo
node plugins/granola/run.mjs "/path/to/meeting.md"
node plugins/granola/run.mjs "/path/to/meetings.json"
```

Markdown exports use the first H1 or filename as the note title. Unchecked checklist items and bullets under “Action items”, “Next steps” or “Tasks” headings become open tasks. Checked items remain in the note body.

JSON accepts one meeting, an array of meetings, or an object containing a `meetings` or `documents` array. Each meeting can supply a `title` plus text in `notes_markdown`, `notes_plain`, `summary_markdown`, `body`, `notes`, `summary` or `content`. Use `tasks` or `action_items` for explicit task strings or objects with a `text` field. Tasks marked with boolean `done` or `completed` are skipped. Repeated task text within a meeting is imported once.

The connector needs read access to the selected export. It runs offline and prints a PluginOutput object targeting the `calls` topic. An unreadable or unsupported export produces a diagnostic on stderr and a nonzero exit status.
