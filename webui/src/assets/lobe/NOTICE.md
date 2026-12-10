<!-- ASSET_GAPS: gitlab, custom -->

# Icon pool attribution

The brand icons in this directory come from
[`@lobehub/icons-static-svg`](https://www.npmjs.com/package/@lobehub/icons-static-svg)
v1.106.0 (MIT license). Files are byte-identical copies of the upstream package
except for a small set of policy-excluded marks; names, colour variants and text
variants are preserved and are not redrawn or restyled. The exclusion list is
enforced by `scripts/lobe_assets.mjs --check`.

`lock.json` records the upstream source, version, license and a SHA-256 for
every file. It is the in-repo source of truth; `node scripts/lobe_assets.mjs
--check` verifies disk ⇄ lockfile.

Icons are used under nominative use to identify the corresponding brand; this
does not imply endorsement or a trademark license. Brand rights remain with their
owners.

The Lobe pool covers AI-ecosystem marks. Generic platform and vendor marks that
are not in the upstream package use the dashboard-icons channel or the site icon
fallback; they are never substituted with an unrelated brand.

Known gaps: `gitlab` is served by the dashboard-icons channel; `custom` is a
generic driver with no brand asset.
