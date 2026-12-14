---
name: review-localization
description: Review missing translation keys, locale fallback, and source call sites in a Lingva project. Use for localization reviews of a pull request or when a user asks which language a key resolves to in the checkout.
---

# Review localization

1. Identify the target locale and the keys or JS/TS files under review. For a pull request, use its changed source files that still exist in the checkout. Ask for the locale if the request and project context leave it unclear.
2. Call Lingva's `check_localization` MCP tool with `locale` and the relevant `keys` or workspace-relative `sourceFiles`. If the report is truncated, narrow the request by key or file. Report dynamic call sites as unresolved.
3. Lead with missing keys and fallbacks. Include the locale that supplies a fallback and the file and line for each available call site. Explain relevant validation findings using their codes and scope the result to a bundle built from the current checkout.

If the tool is unavailable, check the Lingva MCP server status and confirm the project root contains `lingva.config.yaml`. For a repository marketplace install, confirm the client can find a Lingva CLI with the `mcp` command. For a custom portable config, the direct stdio command is `lingva mcp --workspace /path/to/project --config path/to/config.json`.
