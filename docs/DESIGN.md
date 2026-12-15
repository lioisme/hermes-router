# Design system

The console has one visual source of truth: `webui/src/assets/index.css`. This
document describes the token families and the rules for using them; it does not
duplicate literal values. If a value is needed, read the token from the
stylesheet.

## Token families

| Family | Examples | Use |
|---|---|---|
| Brand | `--brand`, `--brand-fg` | Primary actions, focus, active navigation |
| Surface | `--background`, `--card`, `--popover`, `--muted` | Page, card, overlay and subdued areas |
| Text | `--foreground`, `--muted-foreground` | Primary and secondary text |
| Border/input | `--border`, `--input`, `--ring` | Dividers, form controls, focus rings |
| Status | success, warning, destructive | Alerts, badges, destructive actions |
| Radius | `--radius`, `--radius-sm`, `--radius-lg` | Consistent corner geometry |
| Spacing | Tailwind spacing scale | Layout rhythm; avoid arbitrary pixel values |
| Typography | Sans, mono, display | UI text, code, headings |
| Motion | duration/easing tokens | Transitions; respect reduced motion |

Light and dark themes declare the same token names with different values. A
component consumes tokens by name, never a literal colour.

## Accessibility

- Text and icons meet WCAG AA contrast in both themes. The icon contrast gate
  checks the icon and body pairs.
- Every interactive element has a visible focus ring using `--ring`.
- Icon-only buttons have an accessible name.
- Form fields have labels, descriptions and error text associated with the
  control.
- Dialogs and popovers trap focus and restore it on close.
- Motion respects `prefers-reduced-motion`.
- Colour is never the only carrier of status; pair it with text or an icon.

## Layout

- Public pages use a centered content column with generous vertical rhythm.
- The signed-in workspace uses a persistent sidebar on desktop and a sheet on
  mobile.
- The admin console uses the same shell with an admin-specific navigation
  registry.
- Tables collapse to stacked cards or horizontal scroll on narrow screens; they
  do not hide columns silently.
- Empty, loading and error states occupy the same space as the loaded content to
  avoid layout jumps.

## Layout rhythm

Spacing is a four-tier scale; a page does not invent a fifth.

| Tier | Use | Utility |
|---|---|---|
| L1 page | Root stack of a page | `flex flex-col gap-6` |
| L2 card | Content inside a card | `gap-4` (ledger), `gap-3` (dense panel) |
| L3 group | Field group, filter row | `gap-2` |
| L4 inline | Icon with text, chips | `gap-1` |

- Page gutters come from `--gutter-page`; pages never declare their own padding.
- The table stack breakpoint is registered once as `--container-stack` (46rem)
  and consumed as `@min-stack` / `@max-stack`; raw `46rem` literals are allowed
  only in the token declaration and the `StackTable` container-query block.
- Section grids use the named container utilities, not ad-hoc pixel templates.
- A settings section heading (`SettingsGroup`) is `text-base font-semibold`,
  never smaller than the `CardTitle` inside it; the section uses
  `aria-labelledby` to expose its name.
- Settings cards share one width track (`CARD_W.settings`, 896px); do not mix
  narrower and wider cards inside one settings page.

## Typography ramp

| Role | Utility | Notes |
|---|---|---|
| Public hero | `text-4xl` | Landing only |
| Public section heading | `text-lg` | About and long-form pages |
| Page title (h1) | `text-2xl` | Rendered by `PageHeader` |
| Auth card title | `text-xl` | Auth shell only |
| Card title | `text-base` | `CardTitle` default; compact cards use `Card size="sm"` |
| Body / description | `text-sm` | |
| Label / metadata | `text-xs` | |
| Table micro badge | `text-2xs` | Registered token |
| KPI value | `text-2xl` | `StatCards`; hero balance may use `text-3xl` |

A caller never restates a size the primitive already provides; redundant
`CardTitle class="text-base"` is a defect, not a style choice.

## Busy state

- An async button uses `LoadingButton`; it owns `aria-busy`, disabled state and
  the single spinner glyph.
- A standalone busy indicator uses `Spinner` from `components/ui/spinner`.
- `animate-spin` is allowed only on an icon that is itself the rotating glyph;
  a button never assembles its own busy markup.

## Components

- Use the vendored shadcn-vue primitives in `webui/src/components/ui/**` before
  writing a new primitive.
- Business components compose primitives and domain helpers; they do not
  reimplement focus management, positioning or keyboard behavior.
- A new self-built component needs a stated reason and a test. Prefer deleting a
  component over adding a variant nobody uses.
- The secret input is a single component with one controlled reveal affordance.

## Iconography

- Brand and model icons use the checked-in icon pools. Do not redraw, recolour or
  crop upstream brand assets.
- Generic UI icons use the shared icon set.
- An icon that is not in the pool falls back to the site icon or is omitted; it
  is never replaced with an unrelated brand.
- Icons are decorative unless they carry meaning; meaningful icons need an
  accessible label.

## Copy

- Interface copy names the user's object, not the database table.
- Hints explain what a field does; they do not narrate encryption, audit trails,
  restart requirements or other implementation details.
- Error messages state what failed and what the user can do next.
- Numbers, money and dates are formatted through the shared formatters, not
  hand-built strings.

## Token reference

The following token names are declared in `index.css` and consumed by components.
This list is a reference, not a second declaration; the stylesheet remains the
source of truth.

| Token | Role |
|---|---|
| `--background` | Page background |
| `--foreground` | Primary text |
| `--card` | Card surface |
| `--card-foreground` | Card text |
| `--popover` | Popover surface |
| `--popover-foreground` | Popover text |
| `--muted` | Subdued surface |
| `--muted-foreground` | Secondary text |
| `--border` | Dividers and outlines |
| `--input` | Form control surface |
| `--ring` | Focus ring |
| `--primary` | Primary action |
| `--primary-foreground` | Text on primary action |
| `--secondary` | Secondary action |
| `--secondary-foreground` | Text on secondary action |
| `--accent` | Hover/selected accent |
| `--accent-foreground` | Text on accent |
| `--destructive` | Destructive action |
| `--success` | Success status |
| `--success-foreground` | Text on success |
| `--warning` | Warning status |
| `--warning-foreground` | Text on warning |
| `--info` | Informational status |
| `--info-foreground` | Text on info |
| `--tooltip` | Tooltip surface |
| `--tooltip-foreground` | Tooltip primary text |
| `--tooltip-muted` | Tooltip secondary text |
| `--chart-1` | Chart series 1 |
| `--chart-2` | Chart series 2 |
| `--chart-3` | Chart series 3 |
| `--chart-4` | Chart series 4 |
| `--chart-5` | Chart series 5 |
| `--sidebar` | Sidebar surface |
| `--sidebar-foreground` | Sidebar text |
| `--sidebar-border` | Sidebar divider |
| `--sidebar-accent` | Sidebar selected item |
| `--sidebar-ring` | Sidebar focus ring |
| `--brand` | Brand accent |
| `--brand-fg` | Text on brand accent |
| `--radius` | Base corner radius |
| `--font-sans` | UI sans font |
| `--font-mono` | Code and tabular font |
| `--gutter-page` | Page gutter |
| `--overlay` | Scrim |
| `--selection` | Text selection |
| `--market-up` | Positive market direction |
| `--market-down` | Negative market direction |
| `--latency-fast` | Fast latency band |
| `--latency-slow` | Slow latency band |
| `--disabled-opacity` | Disabled control opacity |

## Review checklist

- Tokens only; no literal colours in components.
- Light and dark both checked.
- Keyboard and screen-reader path checked.
- Loading, empty and error states present.
- No layout shift between states.
- No new dependency without an explicit reason.

## Data visualization

Charts consume the shared chart tokens rather than ad-hoc palettes. A series has
a stable colour across charts, and the legend uses the same token as the line or
bar. Tooltips use the tooltip surface tokens, keep the primary value legible in
both themes and show the unit once. Axes use compact unit notation (`K`, `M`,
`B`, `T`) consistently; they do not localize the unit suffix per language. When a
chart has no data, render the empty state instead of an empty frame.

## Loading placeholders

First-load placeholders use the shared primitives (`CardSkeleton`,
`TablePanelSkeleton`, `StatCards :loading`). Their card shell, title/value line
heights, toolbar, table header, page-size rows and pager must match the loaded
content; a skeleton that changes the outline when data arrives is a defect.
Do not hand-build card or table outlines from bare `Skeleton` blocks.
A bare `Skeleton` is allowed only for a single value inside a real card, a
content block whose card shell is already rendered, or a chart placeholder.
`TablePanelSkeleton` mirrors the real `Card` + `FilterBar` + table header +
rows + `PagerBar`; it takes `bare` when the page already renders its own card.

The list skeleton geometry is fixed, not per-page:

| Part | Geometry |
|---|---|
| Section gap | `gap` prop, explicit `0` / `3` / `4`, matching the real `CardContent` |
| Table header | `h-10` (same as `TableHead`) |
| Row body | `divide-y` with no row gap; `h-9` single-line or `h-12` two-line |
| Row count | page size (`PAGE_SIZE_DEFAULT`, `ui.listPageSize`, or the page's pager size) |
| Pager | `mt-4 h-8`, rendered only when the real pager exists |

`TablePanelSkeleton bare` must declare `:gap`; a bare skeleton without an
explicit gap is a defect. `StackTable` no longer owns a loading skeleton; the
only list skeleton is `TablePanelSkeleton`. `scripts/validation/skeleton_standard.mjs`
enforces this.

## Responsive behavior

Layouts are designed mobile-first but reviewed at desktop widths. Mobile is
summary-first: identity, status, amount and the primary action lead the card;
time, channel, protocol, counters and notes below them. All columns stay
visible in the card layout (no expander, no hidden column); `data-col-priority="secondary"`
remains a declaration hint only. A table with six or more columns must declare
a secondary tier or register an exemption with a reason, and genuinely
redundant columns use `data-col-mobile="hidden"` explicitly rather than being
folded away silently.

The sidebar becomes a sheet below the desktop breakpoint. Dense request ledgers are the only
registered wide-scroll exception (see `SCROLL_TABLES`); identification and other
registry tables must not scroll horizontally and use bounded columns with
ellipsis plus tooltip. Tables otherwise collapse into cards rather than hide
columns without a way to reach them. Primary actions stay reachable with one
hand. Touch targets are at least 44 by 44 CSS pixels. Text does not overflow its
container at the longest supported locale string, and truncation always has a
title or tooltip. Dropdown filters open a menu that may grow wider than its
trigger; option labels wrap instead of being truncated, and a truncated trigger
exposes the full selected label through `title`. Fixed overlays (reward dock,
toasts, auth/footer chrome) respect `env(safe-area-inset-*)`; the viewport
declares `viewport-fit=cover`.

