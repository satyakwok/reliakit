# web

The landing page of <https://reliakit.satyakwok.dev/>. A Cargo workspace of
its own (excluded from the root one), never published, with the same rule as
the crates: no third-party package in `Cargo.lock`.

- `site-gen`: the generator, standard library only. It writes `index.html`,
  `id/index.html`, `site/`, `sitemap.xml` and `robots.txt` into the mdBook
  output and replaces the book's `index.html`. It reads the benchmark figures
  from `BENCHMARKS.md` and fails if one is missing.
- `demo`: `reliakit-circuit`, `reliakit-retry`, `reliakit-ratelimit` and
  `reliakit-secret` behind four functions, built for `wasm32-unknown-unknown`
  with no imports and no wasm-bindgen. JavaScript calls the exports by name,
  which needs `#[unsafe(no_mangle)]`, so the crate denies `unsafe_code` and
  allows only that attribute; it has no `unsafe` block.
- `assets`: stylesheet, scripts, favicon, Open Graph image and fonts.
- `e2e`: Playwright tests. A test tool only; it is not part of any Cargo
  manifest.

## Build

```sh
rustup target add wasm32-unknown-unknown
(cd docs/book && mdbook build)
web/build.sh
python3 -m http.server --directory docs/book/book/html
```

## Test

```sh
cd web && cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test
web/build.sh --fixture web/e2e/fixture.json
cd web/e2e && npm ci && npx playwright install chromium firefox webkit && npx playwright test
```

The fixture holds what the crates return natively; the browser tests compare
the WebAssembly results with it.

## Fonts

Inter, Inter Tight and JetBrains Mono, from the Google Fonts repository at
commit `ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9`, under the SIL Open Font
License 1.1 (the `*-OFL.txt` files next to them). Each weight is a static
instance of the variable font, cut to printable ASCII and a no-break space;
[`assets/fonts/make-fonts.sh`](assets/fonts/make-fonts.sh) rebuilds them.

The generator fails if the page uses a character outside that range.
