# Web console

The console is a Vue single-page application built by Vite and embedded into the
gateway binary at compile time.

## Stack

- Vue 3.5, Vue Router, Pinia, vue-i18n
- Vite 8 and TypeScript 5.7
- Tailwind CSS 4, reka-ui, shadcn-vue components
- `@unovis` charts, `@tanstack/vue-query`
- zod, axios, marked, DOMPurify, qrcode

The build script is `vue-tsc -b && vite build`. The output lives in
`webui/dist`; `rust-embed` reads it during the Rust build. `STATIC_DIR` can
override it at runtime.

## Routes

### Public / anonymous

- `/` portal landing (gated by `landing_enabled`)
- `/ecosystem`, `/rankings`, `/models`
- `/about`, `/privacy`, `/terms`
- `/login`, `/register`, `/invite/:invite`, `/verify-email`, `/auth` (OAuth
  callback), `/forgot-password`
- `/403`, catch-all 404

### Signed-in workspace

`/usage`, `/billing`, `/checkout`, `/wallet`, `/credentials`,
`/credentials/new`, `/credentials/:id`, `/invites`, `/rewards`, `/playground`,
`/keys`, `/user/:id`, `/id/:username`, `/settings`, `/sessions`.

`/credentials/new` is the standalone add-credential page: provider, note,
visibility and credential material (authorization flow or pasted secret), with
the same validation-on-submit behavior as before.

`/rewards` is the activity center: activities with their gifts, task progress,
limits and popup flag, the caller's quota cards with a detail/usage dialog, and
the caller's gift issues. Gift-code redemption lives on `/wallet`. Activity
cards show task progress inline and open the full task list from a "view tasks"
dialog, so cards keep a constant height. `/wallet`
covers balance, transactions, top-ups and withdrawals only; it has no code-
redemption form. `/sessions` lists the caller's sessions in the same card/list
grammar as the other tables (user agent, IP, created/last-seen/expires, current
badge) and supports batch revoke/delete plus row actions; it is reachable from
the Appbar user menu rather than the sidebar.

Legacy bookmarks (`/dashboard`, `/logs`, `/payments/:topupNo`, `/producer`,
`/upstream`, `/platform`, `/connections`) redirect to their current homes.

### Admin console

`/console/usage`, `/console/models` (platform and upstream views plus create and
detail pages), `/console/announcements`, `/console/providers` (create, config,
models, credentials), `/console/payments`, `/console/routing`,
`/console/mail`, `/console/users`, `/console/identification`,
`/console/marketing`, `/console/oauth`, `/console/settings`.

`/console/marketing` has four tabs: gifts, tasks, activities and gift codes.
Gift code batches are created and managed there; `/console/redeem-codes`
redirects to the codes tab. `/console/rewards` redirects to
`/console/marketing`.

The admin sidebar has one registry, `webui/src/lib/adminNav.ts`. Old console
paths redirect to the current route.

## Admin console conventions

- **Status is a control, not a label.** Row-level enable/disable uses the shared
  `StatusSwitchCell`; marketing rows call the batch endpoint for gifts, tasks or
  activities with a single id. Read-only state is reserved for immutable facts.
- **Availability is a switch.** Credential rows show the durable enabled state,
  recent failure evidence from call records, and runtime cooling/open state for
  the current instance. The badge is reset on restart or via the reset action;
  enabling a credential validates it first.
- **Lists expose the identity first.** Marketing tables show the human title
  first and the generated code second; task and gift chips render every linked
  entry, with a detail dialog for descriptions, progress and expiry.
- **Dropdown filters share one menu.** Every dropdown-style list filter uses
  `FilterSelect` (searchable single-select,
  `webui/src/components/app/FilterSelect.vue`) with the same visual and keyboard
  behavior as the provider management driver filter; do not use a bare `Select`
  for filtering. This menu swap is the only filter change: everything else keeps
  its original form. Time ranges stay `RangeToggle`; chart view/metric and
  category switches stay `ToggleGroup`. Closed-set menus that were always
  dropdowns (model window/type/modality/tag, billing direction, admin usage
  source/tier/direction, status filters) stay menus, never ToggleGroup (owner
  correction 2026-12-13, reaffirmed 2026-12-14).
- **Sorting is server-side and typed.** The user list accepts
  `sort=username|balance&order=asc|desc`; the header button exposes `aria-sort`.
- **Settings are domain-split.** `console/settings` is organized into site,
  auth, API, inference, billing, data and legal sections. Numeric fields use
  server-published bounds; switches and selects are used for boolean and enum
  values. Sub-sections inside a domain are always expanded; only form-level
  disclosures (for example "new group" inside reserved usernames) collapse.
- **One card width per settings page.** Every settings card uses
  `CARD_W.settings` (896px); `roster` is the same width. The community-group
  editor is its own card under the site section, with labelled fields, icon
  actions, an empty state, a `n/20` counter and delete confirmation.
- **Protocol names are localised at the display layer.** Wire names from
  `GATEWAY_WIRES` are API/database contracts; the console renders
  `webui/src/lib/domain/protocolLabels.ts` labels instead of raw wire names.

## Dashboard and units

- Usage KPI totals carry single-day peaks in their hint tooltips (no colon);
  peak tokens is not a separate card.
- Average RPM/TPM use the trailing 30-day window.
- Token quantity units are a pure frontend preference: English K/M/B/T (default)
  or Chinese 千/万/亿/万亿. Switch them in Settings → Appearance.

## Section toolbars

Filters and primary actions belong to the card of the section they control.
A page-level toolbar is reserved for controls shared by multiple tabs or
sections (for example the global usage filters). A single-table page keeps its
filters inside that table's card.

## i18n

- Languages: `zh`, `en`, `ja`, `ko`, `pt`.
- BCP-47 mapping: `zh-CN`, `en`, `ja`, `ko`, `pt-PT`.
- Dictionaries live in `webui/src/locales/`.
- The server negotiates `Accept-Language` for the document language and
  pre-rendered metadata.
- User-facing copy avoids infrastructure narration; hints explain what a field
  does, not how the database stores it.
- `i18n.spec` enforces key parity, non-empty string leaves, no copied source
  language, duplicate-key detection in the locale sources, dynamic-key domains,
  placeholder parity and message compilation.
  `scripts/lib/locales.mjs` derives the language list from the dictionary files;
  CI runs the marketing driver label gate and `npm run test:i18n`.

## SEO

- `src/lib/seo.ts` is the only route/description registry. The build writes
  `dist/seo-manifest.json`; the gateway's document leg injects title,
  description, canonical, Open Graph, Twitter, `og:locale` and JSON-LD
  (`WebSite` + `Organization`).
- Documents are negotiated with `Accept-Language`; responses carry
  `Content-Language` and `Vary: Accept-Language`, so caches cannot mix
  languages.
- The same URL serves all five languages, so no `hreflang` alternates are
  emitted (they require distinct URLs). Per-language path prefixes are a
  separate routing project, not a metadata change.
- `/robots.txt` and `/sitemap.xml` are runtime endpoints derived from the same
  registry; private prefixes are `noindex` and `Disallow`ed.

## Build and pre-render

```bash
cd webui
npm ci
npx vue-tsc -b --force
npm run lint
npx vitest run
npm run build
```

- CI builds with `HERMES_ROUTER_SOURCEMAP=hidden` and strips the maps before the
  dist is embedded; a plain `npm run build` omits source maps.
- `npm run prerender` produces static snapshots for public pages; the gateway
  serves them with a runtime CSP nonce and localized metadata.
- `scripts/webui_prerender.mjs` defines the pre-render scope.

## Loading and layout conventions

- First-load placeholders use the shared primitives: `CardSkeleton`,
  `TablePanelSkeleton` and `StatCards :loading`. Do not hand-build a skeleton
  outline from bare `Skeleton` blocks; the primitives mirror the real card,
  toolbar, table header, page-size rows and pager. `TablePanelSkeleton` takes
  `bare` plus an explicit `gap` (`0`/`3`/`4`) for pages that already render their
  own card shell. List skeleton rows are `divide-y` (no row gap), `h-9`/`h-12`,
  header `h-10`, pager `mt-4`. `StackTable` has no loading skeleton;
  `skeleton_standard.mjs` enforces the single list skeleton.
- Dense tables declare `data-col-priority="secondary"` for time, channel,
  protocol, counters and notes. Below the stack breakpoint every column stays
  visible in the card (no `More` expander); identity, status, amount and the
  primary action lead the card. Genuinely redundant columns use
  `data-col-mobile="hidden"` explicitly instead.
- `PieChart` owns a fixed chart area (`h-64`) and keeps its legend in normal
  flow. Do not wrap it in another fixed-height container or the legend will be
  clipped by `Card`'s `overflow-hidden`.
- Identification tables do not opt into `wide-scroll`; long values use
  `TruncatedText` (ellipsis + tooltip) and bounded column tiers.

## Embedded serving

`rust/interface/platform/src/web.rs` serves the embedded assets:

- Hashed assets get long cache headers; HTML is `no-store`.
- The SPA fallback returns `index.html` for known app paths; unknown API paths
  stay JSON 404s.
- Security headers: `nosniff`, referrer policy, `X-Frame-Options: DENY`.
- gzip/Brotli compression is enabled by default and controlled by the
  `response_compression_enabled` setting.
- `/manifest.webmanifest`, `/robots.txt` and `/sitemap.xml` are generated at
  runtime from the brand settings.

## Design and assets

- Design tokens are declared once in `webui/src/assets/index.css`; see
  [DESIGN.md](DESIGN.md).
- Brand icons come from the Lobe icon pool plus the dashboard-icons channel for
  non-AI brands. Their lockfiles record hashes; `lobe_assets.mjs --check`
  verifies the pool.
- Site icons are generated from `webui/public/icon.svg` by
  `scripts/webui_favicon.mjs`; `favicon-lock.json` records the hashes.

## Testing

- Vitest covers stores, components, API clients, i18n keys and formatting.
- Playwright e2e drives a real gateway through `scripts/validation/e2e_run.mjs`.
- The e2e suite covers public journeys, auth, billing, providers, model sync,
  payments, icons and accessibility. A stale binary is a common cause of
  “cannot reproduce”; rebuild before rerunning.
