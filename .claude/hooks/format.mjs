// PostToolUse hook: format the file Claude just wrote, with the tool CI checks it with.
// Never blocks: any failure is ignored and CI still catches it.
import { spawnSync } from 'node:child_process';
import process from 'node:process';
import { extname, relative, resolve } from 'node:path';

let raw = '';
for await (const chunk of process.stdin) raw += chunk;
const input = JSON.parse(raw || '{}').tool_input ?? {};
const root = process.env.CLAUDE_PROJECT_DIR ?? process.cwd();
const file = input.file_path ? resolve(root, input.file_path) : '';
const rel = file && relative(root, file);
if (!rel || rel.startsWith('..')) process.exit(0);

// One command string through the shell, so pnpm.cmd and uv.exe resolve on Windows too.
const run = (cmd) => spawnSync(cmd, { cwd: root, stdio: 'ignore', shell: true });
const q = `"${file}"`;
const ext = extname(file);
if (ext === '.rs') run(`rustfmt --edition 2024 ${q}`);
else if (ext === '.py' && rel.split(/[\\/]/)[0] === 'core')
  run(`uv run --frozen --project core ruff format ${q}`);
else if (['.ts', '.js', '.mjs', '.svelte', '.json', '.css', '.html', '.yml', '.yaml'].includes(ext))
  // prettier skips files listed in .prettierignore
  run(`pnpm exec prettier --write --ignore-unknown ${q}`);
