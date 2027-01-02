#!/usr/bin/env node
// tick: default CLI entrypoint for @si-rpg-engine/tick (works with `npx @si-rpg-engine/tick`).
//
//   tick play <proposals.json> [--seed N] [--log out.json]
//   tick replay <log.json | name.bundle.json>

import { spawnSync } from 'node:child_process';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const usage = 'usage: tick <play | replay> [args...]\n';
const [subcommand, ...rest] = process.argv.slice(2);

if (!subcommand || subcommand === '--help' || subcommand === '-h') {
  process.stdout.write(usage);
  process.exit(0);
}

/** @type {Record<string, string>} */
const commands = {
  play: join(here, 'play.js'),
  replay: join(here, 'replay.js'),
};

const target = commands[subcommand];
if (!target) {
  process.stderr.write('unknown subcommand: ' + subcommand + '\n' + usage);
  process.exit(2);
}

const result = spawnSync(process.execPath, [target, ...rest], { stdio: 'inherit' });
if (result.error) {
  process.stderr.write('error: ' + result.error.message + '\n');
  process.exit(2);
}
process.exit(result.status ?? 1);
