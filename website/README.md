# NestJX Website

Landing page for **NestJX**, built with React 19, TypeScript (strict), Tailwind CSS v4, Motion, and Bun.

Kept deliberately outside the root `workspaces` array so library/CI verification stays fast and isolated. Deploy the static `dist/` output anywhere (Cloudflare Pages, Vercel, Netlify, or GitHub Pages) or extract this directory into its own repository whenever needed.

The original standalone HTML prototype is preserved at `reference/prototype.html`.

## Data Sync (Single Source of Truth)

`scripts/sync-data.ts` automatically generates `src/generated/site-data.json` from the monorepo before every `dev`, `build`, and `typecheck`:

- **Version:** `packages/platform-rust/package.json` (verified against `Cargo.toml` `[workspace.package].version`)
- **Release binary size:** `README.md` (`examples/native-rest-api` Linux x64 artifact)
- **Crate topology & dependencies:** `crates/*/Cargo.toml` (`[dependencies]` section only)
- **Benchmarks:** latest `workingTreeDirty: false` 4-tier `benchmarks/results/cost-efficiency-*.json` per scenario

## Scripts

```bash
bun install
bun run sync    # regenerate src/generated/site-data.json from the repo
bun dev         # sync + local dev server with HMR
bun run typecheck # sync + typecheck
bun run build   # sync + production static bundle in ./dist (also updates meta tags)
bun start       # serve via Bun
```
