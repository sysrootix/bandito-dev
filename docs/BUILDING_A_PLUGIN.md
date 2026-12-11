# Building a Source Plugin for Bandito

Bandito plugins live in `plugins/<plugin-name>/` and follow a tiny, language-agnostic contract so anyone can submit a PR in one evening.

## Plugin Structure
```text
plugins/my-source/
├── plugin.json      # Metadata (id, name, description, entry command)
├── run.mjs          # Executable or script printing normalized JSON to stdout
└── README.md        # Setup & permissions
```

## Output JSON Contract
A plugin prints a single JSON object to stdout:

```json
{
  "plugin_id": "granola",
  "items": [
    {
      "topic_id": "calls",
      "title": "Design Review Call",
      "body": "Summary of decisions...",
      "source_label": "Granola",
      "tasks": [
        "Finalize macOS app design"
      ]
    }
  ]
}
```

Copy `plugins/_template/` to start your plugin!
