# Translation files for an app, docs, and a blog

Run these commands from this example directory with a Lingva CLI that supports
file declarations.

```bash
lingva check
lingva bundle --locale ru --format json
lingva document get docs.getting-started --locale ru
lingva document get blog.launch --locale ru
lingva publish --local-only --output-dir artifacts
```

The Russian bundle includes the keys `home` and `checkout.pay` from JSON and
YAML. Each article resolves by one key and is exported as its own Markdown file
under `artifacts/documents/`. The guide shows different source and target paths.
The blog uses a shared locale path template.

To edit one part of an article, export its segments, keep the segment IDs and
source hashes, and put the translated words in `text`. For an existing target,
the input can contain only the segments you want to update.

```bash
lingva document extract docs.getting-started --output edits.json
```

Translate the selected segment text in `edits.json`, then apply the edits.

```bash
lingva document apply docs.getting-started --locale ru --input edits.json --dry-run
lingva document apply docs.getting-started --locale ru --input edits.json
```
