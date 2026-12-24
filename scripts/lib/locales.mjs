import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

/** `hermes-web/src/locales/*.ts` 是语种清单的唯一真值源。 */
export function localeNames(repoRoot = defaultRoot()) {
  const dir = path.join(repoRoot, '..', 'hermes-web', 'src', 'locales')
  const names = fs
    .readdirSync(dir)
    .filter((file) => file.endsWith('.ts') && !['index.ts', 'langs.ts'].includes(file))
    .map((file) => file.slice(0, -3))
    .sort()
  return ['zh', ...names.filter((name) => name !== 'zh')]
}

export function defaultRoot() {
  return path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..')
}
