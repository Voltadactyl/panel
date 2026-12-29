<img src="https://raw.githubusercontent.com/Voltadactyl/.github/main/img/banner.png" alt="Voltadactyl" width="100%">

Voltadactyl is a self-hosted panel for deploying your apps.

Soon™

[![CI](https://shieldcn.dev/github/ci/Voltadactyl/panel.svg?workflow=ci.yml&branch=main)](https://github.com/Voltadactyl/panel/actions/workflows/ci.yml)

## Development

The backend is Rust (Axum and Postgres) and the frontend is Next.js with TypeScript and shadcn/ui. You need stable Rust, Node.js 22, pnpm and Docker.

Start Postgres:

```bash
docker run -d --name voltadactyl-dev-db -e POSTGRES_PASSWORD=dev -p 127.0.0.1:5432:5432 postgres:17-alpine
```

Start the backend on port 4000:

```bash
cd backend && DATABASE_URL=postgres://postgres:dev@127.0.0.1:5432/postgres cargo run
```

In another terminal, start the frontend on port 3000:

```bash
cd frontend && pnpm install && pnpm dev
```

`cargo test` needs the same `DATABASE_URL`. It creates a separate database for each test.

## Accounts

The first time you open the panel, it asks you to create the first account. That account is the admin and can add other accounts on the Admin page. Do this right after deploying, because until then anyone who opens the panel can.

## Deploy on Dokploy

Create a **Compose** service from this repository. It runs the panel and its Postgres database.

- **Compose path:** `./docker-compose.yml`
- **Environment:** `POSTGRES_PASSWORD=` followed by a long random password
- **Domain:** service `panel`, container port `3000`, with HTTPS on

Set the password before the first deploy. Postgres keeps the first one it starts with.
