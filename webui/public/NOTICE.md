# `public/` asset attribution

Files in `public/` are copied byte-for-byte into `dist/` by Vite and embedded in
the gateway binary by `rust-embed`, so they are served directly at runtime.

## Site mark

- `icon.svg` is the project mark and the single source for the raster exports.
- `icon-touch.png`, `icon-192.png`, `icon-512-maskable.png` and `favicon.ico`
  are generated from `icon.svg` by `scripts/webui_favicon.mjs`.
- `favicon-lock.json` records dimensions and SHA-256 hashes; `--check` verifies
  disk ⇄ lockfile ⇄ source.
- The mark identifies this project only and may not be used to imply endorsement
  by the project or its contributors.
