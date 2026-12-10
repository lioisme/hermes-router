import { existsSync, readFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { expect, test } from 'vitest'
import { ASSET_LEDGER, CREDITS } from '@/lib/domain/credits'

/**
 * About-page credits stay self-contained: every credited project has a name,
 * license and homepage, and every asset ledger we point at ships with the
 * repository.
 */
const here = dirname(fileURLToPath(import.meta.url))
const repoRoot = resolve(here, '..', '..', '..', '..')

test('credits are complete', () => {
  expect(CREDITS.length, 'credit list must not be empty').toBeGreaterThan(0)
  for (const c of CREDITS) {
    expect(c.name, `${c.id} name`).toBeTruthy()
    expect(c.license, `${c.id} license`).toBeTruthy()
    expect(c.homepage, `${c.id} homepage`).toMatch(/^https:\/\//)
  }
})

test('asset ledgers exist and are non-empty', () => {
  expect(ASSET_LEDGER.length, 'asset ledger must not be empty').toBeGreaterThan(0)
  for (const row of ASSET_LEDGER) {
    const p = join(repoRoot, row.path)
    expect(existsSync(p), `${row.path} must exist`).toBe(true)
    expect(readFileSync(p, 'utf8').length, `${row.path} must not be empty`).toBeGreaterThan(0)
  }
})
