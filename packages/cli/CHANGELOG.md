# 0.1.7

- Configure JSON, YAML, TOML, XML string resources, and CSV dictionaries through `translationFiles`. JSON remains the default.
- Load an entire Markdown document by key and use `lingva document get`, `extract`, and `apply` to work with its translations.

# 0.1.6

- Add `lingva auth sso --organization-id <id>` to verify Business organization SSO for the current native account and access token.
- Keep provider credentials in the browser flow; SSO verification does not create memberships or change project API keys.

# 0.1.5

- Install only the customer `lingva` command.
- Remove local server and emulator library exports.
- Keep the customer library API and native JS/TS configuration bridge.
