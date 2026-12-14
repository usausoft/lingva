# Lingva MCP developer preview implementation plan

GitHub tracks the [preview](https://github.com/usausoft/lingva/issues/20), [implementation](https://github.com/usausoft/lingva/issues/21), [setup guide](https://github.com/usausoft/lingva/issues/22), and [pilot](https://github.com/usausoft/lingva/issues/23).

**Goal**

Let a coding assistant answer which translations in the current checkout are missing or use a fallback, and show developers the affected keys and call sites before they open a pull request.

**Architecture**

Add `lingva mcp --workspace <directory> [--config <file>]` to the existing Rust CLI. A local stdio server exposes one read-only `check_localization` tool. The server uses the CLI's translation validation, source extraction, and bundle resolution. npm and Python continue to install and launch the engine.

**Preview scope**

- The person installing the server chooses a workspace and a portable Lingva YAML or JSON project config. The default is `lingva.config.yaml` in the workspace root.
- The tool requires a configured `locale`. Optional `keys` and `sourceFiles` focus the report on a pull request or feature. With neither selector, report on the project dictionary. Combined selectors use the union of both inputs.
- Report resolved source locales, fallback and missing keys, static JS/TS call sites, dynamic call sites, and relevant validation findings. Return workspace-relative paths and no raw source, translation values, or credentials. Bound report size and make truncation visible.
- Read project inputs inside the chosen workspace. Reject paths that escape it, executable configs, and symlinked inputs. An outstanding CLI transaction requires recovery through a normal CLI command before inspection can continue.
- The pilot is account-free and runs locally. A later hosted pilot can compare local findings with published bundles for a named environment.

**Review focus**

- Resolve a missing target key through the configured fallback locale and then the default locale, using the bundle's resolution rules.
- Treat missing translations as reported findings. Reserve MCP tool errors for inputs or projects the server cannot inspect.
- Preserve inline resources, declared translation files, and metadata. Reject external or symlinked input paths before loading project and source content.
- Keep files, transaction recovery state, and stdio output consistent across calls. Only protocol messages go to stdout.
- Check the packaged native behavior without changing publication workflows, licenses, or install adapter ownership.

## 1. Implement the local tool

- [x] Add process-level tests in `crates/lingva-cli/tests/mcp_contract.rs`. Headless tests initialize over stdio, list the tool, check a French checkout that resolves one key through fallback, and report an undeclared source key with a relative file and line. Cover invalid arguments, denied inputs, pending recovery, two calls against a changed checkout, and bounded output.
- [x] Add the command in `crates/lingva-cli/src/main.rs` and the server and report in `crates/lingva-cli/src/mcp.rs`. Use the official Rust MCP SDK. Align the declared Rust minimum with the existing locked parser dependency. Send structured results plus text for clients that use text content.
- [x] Factor the portable config read in `config.rs` so inspection can bypass recovery and credentials. Reuse `Project::issues` and the CLI bundle builder. Reuse JS/TS syntax scanning in `extraction.rs`. Preserve ordinary CLI command behavior.
- [x] Keep the engine, lockfile, npm and Python adapter version pins aligned for the next patch after the published engine.
- [x] Run the focused process tests, full Rust suite, Clippy, and `pnpm verify:cli-adapters`.

## 2. Document and verify the candidate

- [x] Add a public setup guide under `apps/docs/docs/installation` and link it from the CLI reference and documentation overview. Document a source build, an explicit workspace path, a local sample prompt, and how to confirm the result without hosted credentials.
- [x] Describe the inputs, results, and how to handle unsupported config, unrecognized locale, and interrupted transaction errors. Explain how local fallback differs from published environment state.
- [x] Run the documented source-build path and a process-level handshake and tool call against the resulting binary. Verify the Rust package and documentation build where the workspace supports them.

## 3. Pilot and publish after repeat use

- [ ] Pilot with five teams on a real localization pull request. Compare time to diagnose the same problem using MCP and the documented CLI workflow. Record setup problems and verdict agreement with CLI output.
- [ ] Proceed to the public preview when at least three teams choose the MCP again on a second pull request and the measured workflow is faster. Publish with the normal CLI release flow, verify clean installs in the pilot clients, and list the server in the official MCP Registry.
