# Prepare Lingva for the plugin directories

The directory packages ship the same read-only Lingva MCP command and shared localization review skill as the repository plugins. Each package includes the native CLI for all five supported targets, a small Node.js launcher, and an example checkout for reviewers. Plugin package versions follow the bundled CLI version.

## Build both packages

Use a successful five-target build from Lingva's standalone CLI workflow. Check that its engine and adapter sources match the intended release revision. The builder reads files from the downloaded artifacts and bundles them without making network requests.

```sh
gh run download RUN_ID --repo usausoft/lingva --pattern 'lingva-*' --dir /tmp/lingva-native
python3 scripts/prepare-plugin-packages.py --archives /tmp/lingva-native --output /tmp/lingva-directories
python3 scripts/smoke-plugin-packages.py /tmp/lingva-directories
```

Choose new directories for each build. The builder also accepts a flat directory of native archives from the CLI release. The output contains the two staging directories, matching ZIP files, and SHA-256 checksums. The smoke test unpacks both ZIPs, runs their launch commands on the host, and checks the example's fallback, missing keys, source locations, and read-only behavior.

## Review the OpenAI package

Use `lingva-openai-<version>.zip` for the desktop-only submission. The package includes listing icons, product and policy links, release notes, five positive examples, and three negative examples. Open the packaged example as a separate project when recording the reviewer walkthrough. Use the example in that recording and supply its accessible URL in the portal before submitting. Local MCP submissions require an allowlisted organization. The packaged [reviewer setup](openai/reviewer-setup.md) documents project binding for clients that start the server in its installed package directory. Verify the actual desktop install obtains the project's working directory before publishing. [OpenAI desktop-only submissions](https://developers.openai.com/plugins/deploy/desktop-only) · [Review information](https://developers.openai.com/plugins/deploy/submission#complete-review-information)

## Review the Claude package

Use the complete `lingva-claude` staging directory as the plugin folder when the release revision is ready for review in GitHub. Run `claude plugin validate --strict /tmp/lingva-directories/lingva-claude` and test a clean Claude Code installation from a temporary marketplace or by loading the extracted plugin folder. The folder has a directory README and the applicable Lingva license files. Anthropic sends included executables for review. Use the directory portal to run its validation on the submission revision. [Claude directory submission](https://claude.com/docs/plugins/submit) · [Pre-submission checklist](https://claude.com/docs/plugins/pre-submission-checklist)
