# Vendored Open Slide

`open-slide-core-2.7.0-lattice.b74fa87.tgz` is `@open-slide/core` built from upstream
[open-slide/open-slide](https://github.com/open-slide/open-slide) commit `b74fa87`
(`chore(deps): bump vite from 8.4.0 to 8.4.4 (#738)`), the first state of `main` that
has the Text, Shape and Image insert buttons (upstream PR #682) and the 2.6.0 fixes since.
It stands in for the unreleased 2.7.0, so its version is `2.7.0-lattice.<commit>`.
`package.json` pins it with `file:vendor/<name>.tgz`; the staging script installs it
and drops the tarball before the runtime is bundled.

## Rebuild

```bash
git clone https://github.com/open-slide/open-slide && cd open-slide
git checkout <commit>
pnpm install --frozen-lockfile --filter @open-slide/core...
pnpm --dir packages/core build
pnpm --dir packages/core pack          # writes open-slide-core-<upstream version>.tgz
```

Unpack the tarball, set `version` in its `package.json` to `2.7.0-lattice.<commit>`,
repack it as `package/…`, put it here, then update the `file:` pin in
`../package.json`, `VERSION` in `src-tauri/lattice-core/src/presentation.rs` and
`pnpm --dir .. install`.

## Going back to npm

When `@open-slide/core` 2.7.0 (or later) is on npm: set the dependency in
`../package.json` to that exact version, set `VERSION` in `presentation.rs` to it,
`pnpm --dir .. install`, delete this folder and the `vendor` copy and removal in
`scripts/prepare-presentation-runtime.mjs`, and rerun the runtime tests.
