# Vendored shadcn-vue primitives with local changes

`webui/src/components/ui/**` is a vendored copy of the shadcn-vue registry.
Most files stay byte-identical to upstream. The files below carry a deliberate
local change; every one must keep its reason and its test or e2e anchor.

The rule is: **change the call site or the shared style layer first.** A change
inside a vendored primitive is allowed only when the behavior is intrinsic to
that primitive (focus, dismissal, positioning, geometry) and cannot be expressed
at the call site without repeating it everywhere.

| File | Local change | Anchor |
|---|---|---|
| `alert-dialog/AlertDialogContent.vue` | Restore focus on close without scrolling the page | `lib/utils.ts`, `f01-modal-focus-restore` |
| `dialog/DialogContent.vue` | Same focus-restore contract for dialogs | `f01-modal-focus-restore` |
| `dialog/DialogScrollContent.vue` | Legacy scrollable dialog keeps the same focus contract | `f01-modal-focus-restore` |
| `sheet/SheetContent.vue` | Mobile sidebar sheet uses the same modal focus contract | `f01-modal-focus-restore` |
| `checkbox/Checkbox.vue` | Checked geometry and busy behavior single source | `m02-mobile-list-integrity` |
| `input/Input.vue` | `autocomplete="off"` for site-wide text inputs | `j45-form-prefill` |
| `field/FieldLabel.vue` | Required marker plus screen-reader text | `field-label-a11y.spec` |
| `select/SelectContent.vue` | Popper positioning default | `j19-billing-columns` |
| `table/TableCell.vue` | `min-w-0 overflow-hidden` baseline for truncation | `unbounded-value.spec` |
| `table/TableHead.vue` | Header text must not be clipped by its own width | `unbounded-value.spec` |
| `tooltip/TooltipContent.vue` | Tooltip surface tokens and centered placement | `icon_contrast.mjs`, `t01-touch-tooltip` |
| `sidebar/SidebarInset.vue` | Single `<main>` landmark plus registry geometry | `m01-mobile-no-page-overflow` |
| `sidebar/SidebarProvider.vue` | Registered deviation: provider width/height tokens | `m01-mobile-no-page-overflow` |
| `sonner/Sonner.vue` | Registered deviation: toast surface token | `theme_contract.mjs` |
| `calendar/RangeCalendar.vue` | Shared range-calendar wrapper with the same keyboard model | `date-picker-display.spec` |
| `chart/ChartContainer.vue` | Axis text uses chart tokens and tabular numerals | `icon_contrast.mjs` |
| `chart/ChartTooltipContent.vue` | Caller-supplied number formatting | `lib/number.ts` tests |

Upstream updates must be applied with the change re-applied on top; a plain
copy over this tree loses the anchors above. The private `shadcn_diff` gate
remains the machine check for the owner's checkout; this document is the
public, human-readable registry.
