---
sidebar_position: 1
slug: /
---

# Introduction to Lingva

Lingva provides translation runtimes, a customer CLI, and portable translation resources. Start with Remote: manage translations in Lingva and deliver published bundles to your application. Local remains a fallback for offline delivery.

**New to the hosted workspace?** [Watch the video walkthroughs](./workspace.md#video-onboarding) to set up a project, review translations, and find the settings for connecting your app.

<span id="what-is-broken-today" />
<span id="what-lingva-aims-to-provide" />
<span id="current-mvp" />
<span id="collaboration-without-chaos" />

## What you can use today {#what-you-can-use-today}

- JavaScript translation lookup, locale fallback, interpolation, typed keys, and variants.
- React, Next.js, Angular, Vue, and Svelte integrations.
- Node, Electron, and Docusaurus runtime adapters.
- Python `lingva-sdk` for local and authenticated hosted translation loading.
- One Rust CLI engine with npm and Python installation adapters.
- Validation, extraction, import/export, generated types, manifests, and bundles.
- Hosted pull/push, draft review, publication, and delivery refresh through customer commands.

Swift, Kotlin, and Flutter clients are source previews. Their ecosystem registry releases remain planned. See [Native bundles](/installation/native-bundles).

The npm and Python CLI adapters are available at version `0.1.10`. Check your installed CLI with `lingva --version`.

<span id="how-to-use-lingva-today" />
<span id="developer-experience-first" />

## Start with Remote (recommended) {#start-with-remote-delivery}

1. Create a Lingva account and a project in the workspace.
2. [Install the CLI](/installation/overview), then run `lingva auth login`.
3. Run `lingva init --mode remote --sdk vanilla`, or select your framework's SDK.
4. Copy delivery settings from the project's **Consumer application setup** and create a `delivery:read` SDK key.
5. Prepare translations, run `lingva check`, then `lingva push --invalidate`, and verify that your application loads the published bundle.

Follow [Integration paths](/installation/integration-paths) for the complete setup. Keep publishing credentials outside browser code.

## Fallback: Local-only delivery {#start-with-local-delivery}

1. [Install the CLI](/installation/overview).
2. Run `lingva init --mode local --no-auth --sdk vanilla`, or select the SDK for your framework.
3. Edit `.lingva/translations/{locale}.json` and run `lingva sync`.
4. Use the generated integration in your application.
5. Run `lingva check` in CI to catch validation errors and generated-file drift.

Local delivery uses repository resources and needs no hosted credentials. [Configuration](/installation/configuration) explains how local and remote sources differ.

<span id="philosophy" />
<span id="principles" />
<span id="zero-lock-in" />

## Portable resources {#portable-resources}

Translation JSON and generated bundles remain part of your application's delivery workflow. You can import existing resources, export translations, and choose local or hosted loading.

Public SDKs and customer tooling are available under their applicable Lingva licenses. Hosted services are a separate product. An operator-supported self-hosted bootstrap is still planned.

<span id="product-direction" />
<span id="near-term" />
<span id="longer-term" />
<span id="ai-as-an-assistant" />
<span id="next-steps" />

## Find the right guide {#find-the-right-guide}

- [Documentation overview](/overview): choose a task and integration.
- [CLI reference](/installation/cli): customer commands and automation.
- [Customer workspace](/workspace): hosted projects, review, and delivery workflows.
- [Progress checklist](/progress): implemented public capabilities.
- [Roadmap](/roadmap): planned work and distribution boundaries.
