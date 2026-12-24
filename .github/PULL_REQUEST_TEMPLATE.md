## Summary

<!-- What does this PR change and why? Link related issues: Fixes #N -->

## Changes

-
-

## Checklist

- [ ] `cd ../hermes-web && npm ci && npm run build` then `node scripts/webui_sync.mjs` (required before any cargo command)
- [ ] Sibling `../hermes-core` matches `.github/hermes-core-revision`
- [ ] Sibling `../hermes-driver` matches `.github/hermes-driver-revision`
- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace -j 2`
- [ ] `cd ../hermes-web && npx vue-tsc -b --force && npm run lint && npx vitest run`
- [ ] `node scripts/validation/driver_set.mjs .`
- [ ] `node scripts/validation/public_hygiene.mjs . --brand --baseline --forbidden`
- [ ] `node scripts/validation/doc_refs.mjs .`
- [ ] No secrets or API keys committed
- [ ] Docs / CHANGELOG updated when behavior changed
