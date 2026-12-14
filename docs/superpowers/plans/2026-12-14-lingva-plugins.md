# Lingva plugins implementation plan

Tracked in [Lingva #27](https://github.com/usausoft/lingva/issues/27).

**Goal**

Let developers install Lingva from a repository marketplace in Codex or Claude Code and use the same localization review skill and local MCP server in either client.

**Architecture**

Package one shared `review-localization` skill under `plugins/lingva`. Use each client's manifest and a separate stdio declaration where it selects the workspace. The installed Lingva CLI supplies the MCP server.

## Implementation

- [x] Add `.agents/plugins/marketplace.json` for Codex and `.claude-plugin/marketplace.json` for Claude Code. Point both at `./plugins/lingva`.
- [x] Add each client manifest under the plugin directory. Codex uses its compatibility manifest with no MCP working-directory override. Claude Code passes its project directory to `lingva mcp --workspace`.
- [x] Add `plugins/lingva/skills/review-localization/SKILL.md`. Guide the assistant to check a target locale and relevant JS/TS files, report missing keys and fallback locales with source locations, and distinguish dynamic calls. The review skill returns findings for the current checkout.
- [x] Describe the installed CLI prerequisite, both repo-marketplace installs, and a prompt in the English and Russian setup guides. Keep the direct stdio setup available.
- [x] Verify both clients discover the package, validate the skill, and exercise the MCP configuration against a sample checkout. Run the public docs tests and builds.

[Pilot #23](https://github.com/usausoft/lingva/issues/23) tracks installation and diagnosis using the plugins.

## Review focus

- Installed CLI lookup from the client's launch environment.
- Source paths resolve from the project checkout when the plugin lives in a different directory.
- The skill handles a missing target locale, dynamic calls, and truncated output without overstating coverage.
- Catalog paths, manifest references, and English/Russian setup steps stay aligned.
