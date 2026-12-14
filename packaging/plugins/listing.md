# Lingva

![Lingva](assets/lingva.png)

Review localization changes as you work in Codex or Claude Code. Lingva shows which message keys resolve in a target locale, which use a fallback, and which are missing. It can find the file and line of translation calls in JavaScript and TypeScript, so you can check the strings touched in a pull request.

Open a trusted project with a portable `lingva.config.yaml` in its root. Ask Lingva to review a locale and the keys or files you care about. The bundled Lingva CLI runs locally and returns its findings to your coding client. The client needs Node.js on its launch path.

Supported platforms are macOS on Apple Silicon and Intel, Linux on ARM64 and x64, and Windows on x64.

For a trial, copy the bundled `example` directory to a project folder and open it in your client. Ask Lingva to check `src/checkout.js` for Russian (`ru`). The report should show an English fallback for `checkout.pay`, a missing translation for `checkout.refund`, and a Russian translation for `home`.
