---
sidebar_position: 11
---

# Lingva plugins and MCP developer preview

Install Lingva in Codex or Claude Code to review missing message keys and locale fallback before opening a pull request. Each plugin bundles a `review-localization` skill and connects to the local Lingva MCP server. The preview works without a Lingva account.

## Build and connect {#build-and-connect}

Build the candidate CLI from the Lingva checkout with Rust 1.90 or later.

```bash
cargo build --locked --package lingva
```

For the plugins, start the client from an environment where `lingva` is on `PATH`. In a macOS or Linux shell, use the following with the absolute path to your Lingva checkout.

```bash
export PATH="/absolute/path/to/lingva/target/debug:$PATH"
lingva --version
```

Open the project you want to check. The plugin uses `lingva.config.yaml` at that project's root. Use [direct MCP setup](#connect-mcp-directly) for a portable config at a custom path.

## Install in Codex {#install-in-codex}

Add the Lingva checkout as a marketplace and install its plugin. Use the path to the checkout that contains the plugin.

```bash
codex plugin marketplace add /absolute/path/to/lingva
codex plugin add lingva@lingva
```

Start a new session in the project and ask Codex to use the Lingva localization review skill.

## Install in Claude Code {#install-in-claude-code}

Run these commands from the project you want to check. The local scope applies the plugin to your sessions in that project.

```bash
claude plugin marketplace add /absolute/path/to/lingva
claude plugin install lingva@lingva --scope local
```

Start a new session and use `/lingva:review-localization` with the locale and the files or keys under review.

## Connect MCP directly {#connect-mcp-directly}

In your MCP client, configure a local stdio server named `lingva`. For [Codex](https://developers.openai.com/codex/mcp), add this to `config.toml`.

```toml
[mcp_servers.lingva]
command = "/absolute/path/to/lingva/target/debug/lingva"
args = ["mcp", "--workspace", "/absolute/path/to/your/project"]
```

Use the full path to the binary returned by your build. On Windows, the binary is named `lingva.exe`. Set `--workspace` to a checkout you trust. The default config is `lingva.config.yaml` in that directory. To select a portable YAML or JSON config elsewhere in the checkout, append `"--config", "config/lingva.config.json"` to the arguments.

## Try a check {#try-a-check}

To use the [translation files example](https://github.com/usausoft/lingva/tree/main/examples/file-translations), point the server's workspace at `examples/file-translations` in your checkout. Try this prompt.

> Use Lingva to check `checkout.pay` and `checkout.refund` for Russian (`ru`). Which key can the bundle resolve?

The report shows `checkout.pay` as resolved in `ru` and `checkout.refund` as missing. To see fallback, work in a scratch copy of the example and replace `locales/ru/checkout.yaml` with an empty mapping (`{}`). The next report shows `checkout.pay` falling back to `en`.

For a pull request, give your assistant the target locale and the changed JS or TS files that are present in your checkout. For example, ask it to check French keys referenced by `src/checkout.tsx`.

## Read the report {#read-the-report}

The `check_localization` tool takes a configured `locale` plus optional `keys` and `sourceFiles`. When both inputs are omitted it checks project message keys. Use paths relative to the workspace for up to 32 individual JS or TS files. The tool reports dynamic call sites separately because the static scan cannot resolve their keys.

Each result shows the key, its status, the source locale when it resolves, and any call sites found in the supplied files. `fallback` means the bundle takes the value from another locale. Validation findings include existing issue codes for missing locale messages and variant drift. When `truncated` is true, narrow the request to see more detail for a specific set of keys.

The tool reads portable project inputs in the workspace. Keep config files, dictionaries, and metadata there and use regular files. For an unknown locale, select one from the configured list in the error. For an unfinished translation transaction, run `lingva check` with the same config to let the CLI recover, then retry the tool.

The report describes a bundle built from the local checkout. Inspect the [workspace delivery view](/workspace#delivery-operations) for a published environment. Use [`lingva check`](/installation/cli#local-authoring-sync-check-validate-metadata-apply) to enforce the project's policy thresholds in CI.
