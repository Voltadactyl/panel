<img src="https://raw.githubusercontent.com/Voltadactyl/.github/main/img/banner.png" alt="Voltadactyl" width="100%">

Voltadactyl is a self-hosted panel for deploying your apps.

Soon™

[![CI](https://github.com/Voltadactyl/panel/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Voltadactyl/panel/actions/workflows/ci.yml)

## Development

The backend is Rust (Axum and SQLite) and the frontend is Next.js with TypeScript and shadcn/ui. You need stable Rust, Node.js 22 and pnpm.

Start the backend on port 4000:

```bash
cd backend && cargo run
```

In a second terminal, start the frontend on port 3000:

```bash
cd frontend && pnpm install && pnpm dev
```

There is no login yet, so both only listen on `127.0.0.1`. Don't expose them to the internet.
