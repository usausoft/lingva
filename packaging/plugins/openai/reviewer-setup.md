# Open the Lingva review project in Codex

Extract the ZIP and open a copy of its `example` directory in Codex. Review the checkout using the Lingva skill and the bundled `check_localization` tool.

Codex's Agent Plugins launcher defaults to the installed plugin directory. For clients that use that default, give Codex the trusted project's working directory in its project MCP configuration. Use absolute paths to the unpacked package and the open project in that project's `.codex/config.toml`.

```toml
[mcp_servers.lingva]
command = "node"
args = ["/absolute/path/to/unpacked/launch.cjs"]
cwd = "/absolute/path/to/example"
```

Start a new session and ask Lingva to review `src/checkout.js` for `ru`. The tool should report the English fallback at line 1, the missing key at line 2, and the Russian translation at line 3. The project and bundled package can live in different directories. [Codex MCP configuration](https://learn.chatgpt.com/docs/extend/mcp)
