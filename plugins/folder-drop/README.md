# Folder Drop

With Node.js 18 or newer, run from the repository root:

```sh
node plugins/folder-drop/run.mjs --demo
node plugins/folder-drop/run.mjs "/path/to/notes"
```

The connector reads regular UTF-8 `.txt` and `.md` files directly inside the chosen folder, in filename order. It skips subdirectories and symlink entries. Each file becomes a note in `today`. The first Markdown H1 supplies the title, with the filename stem as a fallback. The body preserves the file contents. Unchecked Markdown checklist items also become open tasks.

The process needs read access to the folder and its selected files. It runs offline. Stdout contains one PluginOutput object, including an empty items array for an empty folder. File errors go to stderr and produce a nonzero exit status.
