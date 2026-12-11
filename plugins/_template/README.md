# Build a source plugin in 15 minutes

Requires Node.js 18 or newer. From the repository root, run the sample with
`node plugins/_template/run.mjs --demo`. To import your own UTF-8 file, replace
`--demo` with its path. The plugin reads its manifest and the selected file.

1. Copy this directory to `plugins/my-source/`. Set the ID, display name and description in `plugin.json`. The entry array gives the command and arguments relative to the plugin directory.
2. Change `load()` to read your source. Keep a small fictional demo in the same format so contributors can try the connector offline.
3. Set `topic_id` to an existing destination in your vault. Fill in a title, a Markdown or plain-text body, the source label and any open tasks as strings. Return one item per note.
4. Run the demo and a real local fixture. Successful imports print one JSON object on stdout. Send diagnostics to stderr and exit nonzero on failure.
5. Update this README with the input formats and permissions your connector uses. Submit the plugin directory and use fictional data in examples.

See the [plugin contract](../../docs/BUILDING_A_PLUGIN.md).
