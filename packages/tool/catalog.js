// CLI data lives separately from user input and log paths. Keep the library's
// cwd-based contract until a command selects the packaged catalog.
import { cpSync, existsSync, mkdirSync, readFileSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { fileURLToPath } from 'node:url';

let catalog = '';

/** @param {string} path */
export function catalogPath(path) {
  return join(catalog, path);
}

/** @param {boolean} [write] */
export function useCliCatalog(write = false) {
  const root = fileURLToPath(new URL('../../', import.meta.url));
  const manifest = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'));
  if (manifest.name === 'si-rpg-engine' && manifest.private === true) {
    catalog = root;
    return;
  }
  const local = resolve('.si-rpg-engine');
  if (write && !existsSync(local)) {
    mkdirSync(local);
    for (const dir of ['predicates', 'worlds']) {
      cpSync(join(root, dir), join(local, dir), { recursive: true });
    }
  }
  catalog = existsSync(local) ? local : root;
}
