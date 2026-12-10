/**
 * Project identity constants.
 *
 * Three facts have one source each and must not impersonate one another:
 *  * project name / repository / license: this file (the repository README and
 *    LICENSE are the same facts in prose);
 *  * version: injected at build time from the root `Cargo.toml`
 *    `[workspace.package].version` (`vite.config.ts::projectVersion()`);
 *  * site brand (`brand_name`, admin-editable) is instance identity and arrives
 *    through `/api/v1/public/config`, not from this file.
 */
export const PROJECT_NAME = 'Hermes Router'

/** Project repository (README badges use the same URL). */
export const PROJECT_REPO_URL = 'https://github.com/lioisme/hermes-router'

/** Official project site (same fact as root `Cargo.toml` homepage). */
export const PROJECT_HOMEPAGE = 'https://hermesrouter.org'

/** Open-source license (AGPL-3.0-only; root `Cargo.toml` and `LICENSE` agree). */
export const PROJECT_LICENSE = 'AGPL-3.0-only'

/**
 * Version injected at build time. The fallback is explicit: `'dev'` never
 * pretends to be a release version.
 */
export const PROJECT_VERSION: string = typeof __PROJECT_VERSION__ === 'string' && __PROJECT_VERSION__
  ? __PROJECT_VERSION__
  : 'dev'
