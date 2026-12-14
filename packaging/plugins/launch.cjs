// Launch only the bundled Lingva engine; workspace inspection belongs to the CLI.
const { spawn } = require('node:child_process');
const { existsSync } = require('node:fs');
const { isAbsolute, join } = require('node:path');
const process = require('node:process');

const binary = join(
  __dirname,
  'server',
  `${process.platform}-${process.arch}`,
  process.platform === 'win32' ? 'lingva.exe' : 'lingva'
);
if (!existsSync(binary)) {
  console.error(`Lingva does not include a CLI for ${process.platform}/${process.arch}.`);
  process.exit(1);
}

// Claude supplies the active project in its environment. A Codex project binding supplies cwd.
const workspace = process.argv[2] === 'claude' ? process.env.CLAUDE_PROJECT_DIR : process.cwd();
if (!workspace || !isAbsolute(workspace)) {
  console.error('Lingva needs the absolute path to the active project.');
  process.exit(1);
}
const server = spawn(binary, ['mcp', '--workspace', workspace], {
  cwd: workspace,
  stdio: 'inherit',
  windowsHide: true,
});
server.once('error', (error) => {
  console.error(`Unable to start Lingva: ${error.message}`);
  process.exitCode = 1;
});
server.once('exit', (code) => {
  process.exitCode = code ?? 1;
});
for (const signal of ['SIGINT', 'SIGTERM']) {
  process.once(signal, () => server.kill(signal));
}
