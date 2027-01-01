// Linux-only release tooling uses Bash and GNU sha256sum. Exercise it in the
// same runner environment as release.yml, without any registry operations.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { appendFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { stageRelease } from './stage-release.mjs';

const root = join(import.meta.dirname, '..');

test('publish preflight checks all four packed archives before any registry access', () => {
  const dir = mkdtempSync(join(tmpdir(), 'si-archives-'));
  try {
    const staging = join(dir, '.release');
    const artifacts = join(dir, 'release-artifacts');
    stageRelease(root, staging);
    mkdirSync(artifacts);
    const manifest = readFileSync(join(root, 'package.json'), 'utf8');
    writeFileSync(join(dir, 'package.json'), manifest);
    const version = JSON.parse(manifest).version;
    const sums = join(artifacts, 'checksums-' + version + '.txt');
    const lines = [];
    const paths = [];
    for (const name of ['frame', 'tick', 'host', 'load']) {
      const packed = spawnSync('npm', ['pack', join(staging, name), '--ignore-scripts', '--silent'], { cwd: artifacts, encoding: 'utf8' });
      assert.equal(packed.status, 0, packed.stderr);
      const path = packed.stdout.trim();
      paths.push(path);
      const sum = spawnSync('sha256sum', [path], { cwd: artifacts, encoding: 'utf8' });
      assert.equal(sum.status, 0, sum.stderr);
      lines.push(sum.stdout);
    }
    const verify = () => spawnSync('bash', [join(root, 'tools/publish-release.sh'), '--verify-only'], { cwd: dir, encoding: 'utf8' });
    writeFileSync(sums, lines.join(''));
    const good = verify();
    assert.equal(good.status, 0, good.stderr);
    writeFileSync(sums, lines.slice(0, 3).join(''));
    assert.match(verify().stderr, /missing checksum for si-rpg-engine-load/);
    writeFileSync(sums, lines.join(''));
    appendFileSync(join(artifacts, paths[3]), 'changed');
    assert.equal(verify().status, 1);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
