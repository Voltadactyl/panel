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

## First-time setup

The first time you open the panel, it guides you through setup:

1. **Your account.** It's the first one, so it becomes the admin.
2. **Email.** Enter your mail server's SMTP details, or skip this and add them later in the admin panel.
3. **Confirm.** Enter the code the panel emails you, which also checks that the mail server works.
4. **Who can join.** Only people you add, or anyone who signs up and confirms their email.

Do this right after deploying, because until then anyone who opens the panel can.

The mail server password is stored unencrypted in Postgres, because the panel needs it to send email. Use one made only for this panel, such as an app password.

## Deploy on Dokploy

Create a **Compose** service from this repository. It runs the panel and its Postgres database.

- **Compose path:** `./docker-compose.yml`
- **Environment:** `POSTGRES_PASSWORD=` followed by a long random password
- **Domain:** service `panel`, container port `3000`, with HTTPS on

Set the password before the first deploy. Postgres keeps the first one it starts with.
