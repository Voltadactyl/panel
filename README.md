<img src="https://raw.githubusercontent.com/Voltadactyl/.github/main/img/banner.png" alt="Voltadactyl" width="100%">

Voltadactyl is a self-hosted panel for deploying your apps, databases and game servers.

[![CI](https://shieldcn.dev/github/ci/Voltadactyl/panel.svg?workflow=ci.yml&branch=main)](https://github.com/Voltadactyl/panel/actions/workflows/ci.yml)

## Install

On a Linux server, this installs Docker if it's missing, and then the panel. It asks for a domain, for HTTPS.

```bash
curl -fsSL https://raw.githubusercontent.com/Voltadactyl/panel/main/install.sh | sudo sh
```

Run it again to update, or use **Admin**, **Updates** in the panel. If you use Dokploy, [add the panel there](docs/dokploy.md) instead.

Open the panel right away, because the first account becomes the admin. **An admin account has full control over the server**, so only make people you trust with that admins.

## Documentation

- [Running the panel](docs/admin.md): setup, updates, the secret key and logging in
- [Services](docs/services.md): apps, databases, game servers, backups and domains
- [Nodes](docs/nodes.md): game servers on other servers, with Wings
- [API](docs/api.md), also for AI assistants
- [Dokploy](docs/dokploy.md)
- [Translations](docs/translations.md), with Tolgee

## Development

The backend is Rust (Axum and Postgres) and the frontend is Next.js with TypeScript and shadcn/ui. You need stable Rust, Node.js 22, pnpm, Docker and an SSH client.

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

`cargo test` needs the same `DATABASE_URL`, and it needs Docker. It creates a separate database for each test and briefly runs a real service.
