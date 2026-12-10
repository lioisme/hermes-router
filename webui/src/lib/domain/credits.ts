import type { MessageKey } from '@/locales'

/**
 * About-page credit data: name / purpose / license / homepage.
 *
 * Purpose strings are i18n keys (`credits.*`, five locales); name, license and
 * homepage are facts and do not vary by locale.
 */

export interface Credit {
  /** Stable identifier (render key) */
  id: string
  /** Display name, spelled as the upstream project spells it */
  name: string
  /** Purpose inside this project — i18n key (five locales) */
  purposeKey: MessageKey
  /** SPDX license identifier */
  license: string
  /** Project homepage */
  homepage: string
  /** Badge icon = simple-icons slug (shields `logo=` parameter) */
  logo: string
  /** Badge background colour (hex without #; brand colour) */
  color: string
  /** Badge foreground tone (white/black; remote SVG does not follow the CSS theme) */
  logoColor: 'white' | 'black'
}

/** Open-source acknowledgements (render order: runtime → icons → UI → charts → server) */
export const CREDITS: Credit[] = [
  {
    id: 'morphicons',
    name: 'morphicons',
    purposeKey: 'credits.morphicons',
    license: 'MIT',
    homepage: 'https://www.morphicons.com',
    logo: 'morphicons',
    color: '#181717',
    logoColor: 'white',
  },
  {
    id: 'lucide',
    name: 'lucide',
    purposeKey: 'credits.lucide',
    license: 'ISC',
    homepage: 'https://lucide.dev',
    logo: 'lucide',
    color: '#f56565',
    logoColor: 'white',
  },
  {
    id: 'lobe-icons',
    name: '@lobehub/icons-static-svg',
    purposeKey: 'credits.lobeIcons',
    license: 'MIT',
    homepage: 'https://github.com/lobehub/lobe-icons',
    logo: 'lobehub',
    color: '#181717',
    logoColor: 'white',
  },
  {
    id: 'reka-ui',
    name: 'reka-ui',
    purposeKey: 'credits.rekaUi',
    license: 'MIT',
    homepage: 'https://github.com/unovue/reka-ui',
    logo: 'reka-ui',
    color: '#181717',
    logoColor: 'white',
  },
  {
    id: 'shadcn-vue',
    name: 'shadcn-vue',
    purposeKey: 'credits.shadcnVue',
    license: 'MIT',
    homepage: 'https://www.shadcn-vue.com',
    logo: 'shadcnui',
    color: '#181717',
    logoColor: 'white',
  },
  {
    id: 'unovis',
    name: 'Unovis',
    purposeKey: 'credits.unovis',
    license: 'Apache-2.0',
    homepage: 'https://unovis.dev',
    logo: 'unovis',
    color: '#181717',
    logoColor: 'white',
  },
  {
    id: 'vue-ecosystem',
    name: 'Vue ecosystem',
    purposeKey: 'credits.vueEco',
    license: 'MIT',
    homepage: 'https://vuejs.org',
    logo: 'vuedotjs',
    color: '#42b883',
    logoColor: 'black',
  },
  {
    id: 'rust-ecosystem',
    name: 'Rust ecosystem',
    purposeKey: 'credits.rustEco',
    license: 'MIT OR Apache-2.0',
    homepage: 'https://www.rust-lang.org',
    logo: 'rust',
    color: '#f74c00',
    logoColor: 'white',
  },
]

/** Technology-stack tour (facts only; license obligations live in `CREDITS`) */
export const TECH_STACK: ReadonlyArray<{
  name: string
  note: string
  logo: string
  color: string
  logoColor: 'white' | 'black'
}> = [
  { name: 'Vue 3', note: 'TypeScript', logo: 'vuedotjs', color: '#42b883', logoColor: 'black' },
  { name: 'Tailwind CSS v4', note: 'Vite', logo: 'tailwindcss', color: '#38bdf8', logoColor: 'black' },
  { name: 'Rust', note: 'Axum', logo: 'rust', color: '#f74c00', logoColor: 'white' },
  { name: 'SQLx', note: 'SQLite', logo: 'sqlite', color: '#0f80cc', logoColor: 'white' },
]

/**
 * Public asset attribution ledgers shipped with the repository.
 * The About page lists the files; the files are the source of truth.
 */
export interface AssetLedgerRow {
  /** Ledger path relative to the repository root (display only) */
  path: string
  /** License summary */
  license: string
  /** One-line purpose — i18n key */
  noteKey: MessageKey
}

export const ASSET_LEDGER: AssetLedgerRow[] = [
  {
    path: 'webui/public/NOTICE.md',
    license: 'See the file for per-asset attribution',
    noteKey: 'credits.ledgerNotice',
  },
  {
    path: 'webui/src/assets/lobe/NOTICE.md',
    license: 'MIT (icon assets; brand rights with their owners)',
    noteKey: 'credits.ledgerLobe',
  },
]
