# MSync Cloud

Open-source companion monorepo for **[Mihon Sync](https://github.com/glc-works/mihon-sync)** — providing a **self-building canonical manga catalog**, **Steam-style social layer** (1–5 star ratings, reviews, and spoiler-tagged per-manga & per-chapter discussions without hosting any chapters or copyrighted media), **Web App**, and **Landing Page**.

## Monorepo Structure

- **`services/api`** — Rust (`Axum`) API + PostgreSQL (`pg_trgm`) migrations.
  - Resolves & deduplicates works automatically using `CanonicalWorkFingerprint` (matching `mihon-sync` + `msync-core`): external tracker IDs first, then exact normalized title/aliases, then trigram similarity.
  - Endpoints: `GET /health`, `GET /v1/works`, `POST /v1/works/resolve`, `GET /v1/works/:work_id`, `PUT /v1/works/:work_id/rating`, `GET/POST /v1/works/:work_id/comments`.
- **`apps/web`** — React + TypeScript + Vite Canonical Catalog & Community Explorer.
- **`apps/landing`** — Mihon Sync official landing page (migrated from `mihon-sync` `gh-pages`).

## Quick Start

```bash
# Run API tests
cd services/api && cargo test

# Build Web App
cd apps/web && npm install && npm run build

# Local dev stack with PostgreSQL (pg_trgm)
docker compose up -d db
cd services/api && cargo run
```

## License

Apache-2.0
