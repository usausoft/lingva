"""Exercise keyed Markdown on a freshly installed Lingva CLI entry point."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import tempfile


KEY = "docs.getting-started"
CONFIG = """\
projectId: cli-release-smoke
locales: [en, ru]
defaultLocale: en
fallbackLocale: en
translationFiles:
  - key: docs.getting-started
    format: markdown
    sourcePath: guide.md
    path: localized/{locale}/guide.md
"""
SOURCE = """\
# Getting started {#start}

Welcome to Lingva.

```bash
lingva --version
```
"""
TRANSLATIONS = {
    "Getting started": "Начало работы",
    "Welcome to Lingva.": "Добро пожаловать в Lingva.",
}


def smoke_document(launcher: Path, version: str) -> None:
    with tempfile.TemporaryDirectory(prefix="lingva-document-") as directory:
        project = Path(directory)
        environment = os.environ.copy()
        for override in ("LINGVA_CLI_BINARY", "LINGVA_CLI_ASSET_BASE_URL", "LINGVA_CLI_VERSION"):
            environment.pop(override, None)
        environment["LINGVA_CLI_CACHE_DIR"] = str(project / "engine-cache")

        def lingva(*args: str) -> str:
            return subprocess.run(
                [str(launcher), *args],
                cwd=project,
                env=environment,
                check=True,
                stdout=subprocess.PIPE,
                encoding="utf-8",
            ).stdout

        installed_version = lingva("--version").strip()
        assert installed_version == f"lingva {version}", installed_version
        (project / "lingva.config.yaml").write_text(CONFIG, encoding="utf-8")
        (project / "guide.md").write_bytes(SOURCE.encode("utf-8"))
        localized = project / "localized/ru/guide.md"

        get_ru = ("document", "get", KEY, "--locale", "ru", "--format", "json")
        fallback = json.loads(lingva(*get_ru))
        assert fallback["key"] == KEY and fallback["locale"] == "ru", fallback
        assert fallback["fallback"] and fallback["sourceLocale"] == "en", fallback
        assert fallback["content"] == SOURCE, fallback

        edits = json.loads(lingva("document", "extract", KEY))
        assert edits["sourceRevision"] == hashlib.sha256(SOURCE.encode("utf-8")).hexdigest()
        assert [segment["text"] for segment in edits["segments"]] == list(TRANSLATIONS)
        for segment in edits["segments"]:
            segment["text"] = TRANSLATIONS[segment["text"]]
        (project / "edits.json").write_text(json.dumps(edits), encoding="utf-8")

        apply = ("document", "apply", KEY, "--locale", "ru", "--input", "edits.json")
        preview = json.loads(lingva(*apply, "--dry-run"))
        assert preview["changed"] and preview["dryRun"] and not localized.exists(), preview
        applied = json.loads(lingva(*apply))
        assert applied["changed"] and not applied["dryRun"], applied

        expected = SOURCE
        for source, translation in TRANSLATIONS.items():
            expected = expected.replace(source, translation)
        assert localized.read_text(encoding="utf-8") == expected
        resolved = json.loads(lingva(*get_ru))
        assert not resolved["fallback"] and resolved["sourceLocale"] == "ru", resolved
        assert resolved["content"] == expected, resolved
        assert (project / "guide.md").read_bytes() == SOURCE.encode("utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version")
    parser.add_argument("channel")
    parser.add_argument("launcher", type=Path)
    args = parser.parse_args()
    smoke_document(args.launcher.absolute(), args.version)
    result = (
        f"Lingva CLI {args.version} from {args.channel} on {platform.system()} "
        f"({platform.machine()}) passed document get, extract, dry run, and apply."
    )
    print(result)
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with Path(summary).open("a", encoding="utf-8") as file:
            file.write(f"- {result}\n")
