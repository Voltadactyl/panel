<img src="https://raw.githubusercontent.com/Voltadactyl/.github/main/img/banner.png" alt="Voltadactyl" width="100%">

Voltadactyl is a self-hosted panel for deploying your apps.

Soon™

[![CI](https://shieldcn.dev/github/ci/Voltadactyl/panel.svg?workflow=ci.yml&branch=main)](https://github.com/Voltadactyl/panel/actions/workflows/ci.yml)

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

## First-time setup

The first time you open the panel, it guides you through setup:

1. **Your account.** It's the first one, so it becomes the admin.
2. **Email.** Enter your mail server's SMTP details, or skip this and add them later in the admin panel.
3. **Confirm.** Enter the code the panel emails you, which also checks that the mail server works.
4. **Who can join.** Only people you add, or anyone who signs up and confirms their email.

Do this right after deploying, because until then anyone who opens the panel can.

## Passwords and two-factor login

Turn on two-factor login under **Settings**, **Security** to also need a code from an authenticator app, on the panel and for SFTP. Do this at least for admin accounts.

People who forget their password can get a code by email. An admin can also make one, or turn off someone's two-factor login, with **Login help** under **Admin**. If no admin can log in anymore, run this in the panel's container. It shows a new password and turns off two-factor login for that account.

```bash
voltadactyl reset-password USERNAME
```

## Services

Admins can add PostgreSQL, MySQL, MariaDB, MongoDB, Redis, Valkey, Adminer, Uptime Kuma, n8n or any Docker image. Open a service to use its console, see its connection details, or stop it.

- **Game servers:** Minecraft, Terraria and Factorio need a public port, which you add on the node's page first.
- **Eggs:** import games from Pterodactyl or Pelican under **Admin**, **Eggs**, with a link or a file. They then show up next to the other game servers. An egg runs its own script and Docker image, so only import ones you trust. They can also run on [Wings](#wings). The panel can't change XML config files for you yet.
- **Minecraft networks:** add Velocity, BungeeCord or Waterfall and enter the names of the servers behind it. On those servers, choose to let players join through a proxy. They then trust the proxy and have no public port.
- **From GitHub:** the panel builds a repository and deploys new commits within about a minute of a push. Without a Dockerfile, it finds out by itself how to run Node.js, Python, PHP, Ruby, Go, Rust and plain websites. If a build fails, the version from before keeps running. Private repositories need an access token.
- **Go back:** the service's page lists its last versions, and can run an earlier one again without building it. That only changes the code, not the data.
- **Docker Compose:** run an app made of several containers as one service. Paste the file, and choose which container gets the domain and public port. Folders such as `./data` become volumes. It can't use other files next to the Compose file or build images, and can't move to another node yet.
- **Private images:** log in to Docker Hub, GitHub or your own registry under **Admin**, **Registries**.
- **Console:** shows a service's output live, and can switch to a shell inside its container. Game servers also have a box to send commands.
- **Files:** browse, edit, upload and download a service's files, also while it's stopped. You can also zip and unpack them, search names and text, and download a file straight from a link. For large uploads, turn on SFTP (see [Deploy on Dokploy](#deploy-on-dokploy)) and use the address on the service's **Files** page with your panel password. With two-factor login on, set your program to ask for the password (in FileZilla, the logon type **Interactive**), so that it can ask for a code too. The first time, the panel builds a small helper image for this on the node.
- **Software:** change a Minecraft server's type and version, and install plugins, mods and modpacks from Modrinth, Hangar and SpigotMC. Modpacks come from Modrinth and change the server's type and version, so back up first.
- **Minecraft settings:** change what's in `server.properties` with normal fields and switches, on the service's **Settings** page.
- **Players:** see who's on a Minecraft: Java Edition server, and kick, ban, op or whitelist them with buttons.
- **Backups:** make, download and restore copies of a service's data. A Minecraft server keeps running while one is made, and other services freeze for a moment. You can make 10 per service, and the panel keeps the newest 7 that a schedule made. They stay on the service's node, unless you add an S3 bucket under **Admin**, **Storage** and choose it on the node's page.
- **Users:** give accounts that aren't admins access to a service, and choose what they can do with it. They don't see other services.
- **Limits:** each service can have a memory, CPU and disk limit. The panel measures disk space every minute and stops a service that uses more, so it can go over for a moment. Builds don't count towards the limits.
- **Between services:** services on the same node share a private network and connect using each other's names.
- **Usage:** every service has graphs of its processor, memory and network use, for up to 30 days. Minecraft servers and proxies also show how many people play. The panel measures once a minute.
- **Domains:** apps and your own images can have a domain with HTTPS. This uses the proxy that comes with Dokploy, so it needs Dokploy on the server the service runs on. Point the domain to that server with an A record first.
- **Game server names:** add a domain that uses Cloudflare under **Admin**, **Domains**, and every new game server gets a name on it, such as `smp.example.com`. The panel makes the DNS records and keeps them up to date. A server can also use someone's own domain, such as `play.example.net`: set it on its **Network** page, which then shows which DNS records to add. Only Minecraft: Java Edition finds the port by itself. For other games, players also enter the port.
- **Public ports:** any service can also have a port that's open to the whole internet, without HTTPS. Without a domain or a public port, a service is private.
- **Databases:** a service can get its own databases, with their own user, on a PostgreSQL, MySQL or MariaDB service of the same node. Add them on its **Databases** page.
- **Schedules:** the panel can start, stop, restart or back up a service, or send a game server a command, every hour, day or week or at other times with cron. A schedule can have several steps with waits in between: warn players, wait 5 minutes, back up, then restart. A time is skipped if the schedule is still busy with the last one.
- **Suspend and reinstall:** a suspended service can't run, but keeps its data. Reinstalling deletes its data and keeps its settings, passwords and backups.
- **Data:** removing a service permanently deletes its data and its backups.

The panel controls Docker through `/var/run/docker.sock`, so **an admin account has full control over the server**. Only make people you trust with that admins.

## Activity

Admins can see who did what in the last 90 days under **Admin**, **Activity**, including what the panel did by itself, such as deploying a new commit. Each service also has its own **Activity** page.

## Name, logo and captcha

Under **Admin** you can give the panel your own name and logo, and protect login and sign-up with Cloudflare Turnstile, hCaptcha or Google reCAPTCHA v2. If the captcha ever stops working and keeps you out, set `VOLTADACTYL_CAPTCHA=off` in the panel's environment and deploy it again.

## API

Admins can add API keys under **Settings**, **API keys**, so that other programs can manage services and nodes. Keys can't be used for accounts, panel settings or the shell.

```bash
curl https://panel.example.com/api/services -H "Authorization: Bearer volta_..."
```

| Request | What it does |
| --- | --- |
| `GET /api/services` | Lists services with their status |
| `GET /api/services/{id}` | Shows one, including its passwords |
| `POST /api/services` | Adds one, such as `{"name": "cache", "template": "valkey", "memory_mb": 256}` |
| `POST /api/services/{id}/start` | Also `stop`, `restart`, `suspend`, `unsuspend`, `reinstall` and `deploy` |
| `POST /api/services/{id}/deploys/{deploy}` | Goes back to an earlier version. The service's `deploys` lists them. |
| `PUT /api/services/{id}/compose` | Changes its Compose file and runs it, such as `{"compose": "services: ...", "main": "web"}` |
| `POST /api/services/{id}/command` | Sends a command to a game server, such as `{"command": "list"}` |
| `PUT /api/services/{id}/address` | Sets the name of a game server, such as `{"address": "smp.example.com"}`. `GET` shows its DNS records. |
| `GET /api/services/{id}/usage?range=day` | Shows what it used in the last `hour`, `day`, `week` or `month` |
| `GET /api/services/{id}/files?path=/data` | Lists a folder. `DELETE` deletes a file or folder. |
| `POST /api/services/{id}/files/zip` | Zips `{"folder": "/data", "names": ["world"], "name": "world.zip"}`. `/unzip` takes `path` and `to`, and `/fetch` takes `url` and `folder`. They go on in the background: `GET .../files/task` says how that goes. |
| `GET /api/services/{id}/files/content?path=/data/a.zip` | Downloads a file. `POST` saves the request's body as one. |
| `POST /api/services/{id}/move` | Moves it, such as `{"node_id": 2, "public_port": 25565}` |
| `POST /api/services/{id}/databases` | Adds a database, such as `{"host_id": 3, "name": "luckperms"}`. `GET` lists them with their passwords. |
| `POST /api/services/{id}/schedules` | Adds a schedule, such as `{"cron": "0 4 * * *", "timezone": "Europe/Amsterdam", "action": "restart"}`. For several steps, send `"steps": [{"action": "command", "command": "say Restarting soon"}, {"action": "wait", "seconds": 300}, {"action": "restart"}]` instead of `action`. `GET` lists them, and `PUT .../schedules/{schedule}` replaces one. |
| `POST /api/services/{id}/backups` | Makes a backup. `GET` lists them, and `GET /api/services/{id}/backups/{backup}` downloads one. |
| `PUT /api/services/{id}/settings` | Sets its limits, such as `{"memory_mb": 512, "cpus": 1, "disk_mb": 2000}`. Limits you leave out are removed. |
| `DELETE /api/services/{id}` | Removes it with all of its data |
| `GET /api/templates` | Lists what you can add |
| `GET /api/nodes` | Lists nodes |
| `GET /api/allocations` | Lists the ports of all nodes |

Send JSON with `Content-Type: application/json`. Errors come back as `{"error": "..."}`.

### AI assistants

Assistants that support MCP can manage services through `https://panel.example.com/api/mcp` (Streamable HTTP), with an API key in the header `Authorization: Bearer volta_...`. Assistants that can only log in with OAuth don't work yet.

They can add, start, stop and restart services, send commands, read logs, change files, make backups and manage schedules. They can't remove services, and passwords in a service's settings are hidden, but they can read any file of a service. Use a read-only key if an assistant should only look.

## Nodes

Nodes are the servers your services run on. The panel's own server is the first one. To add another, open **Nodes** under **Admin**, choose **Add node** and follow the steps. The other server needs Docker and SSH, and the panel has to be able to reach its SSH port.

- **Access:** the panel logs in with its own SSH key, which can only be used for forwarding connections, not for a shell. Access to Docker still means full control over that server.
- **Identity:** the panel remembers a server's identity when you add it, and refuses to connect if that changes.
- **Moving:** a service can move to another node with its data. It's stopped while its data is copied through the panel, and the old copy is only deleted once the new one runs. If it has a domain, point that to the new server afterwards.
- **Allocations:** the ports on a node that services can open to the internet. Open a node to add them, as single ports or ranges. A service can then use a free one as its public port.
- **When a node is offline:** its services keep running, and the panel reconnects by itself.

### Wings

Game servers from eggs can also run on Wings, either the one from [Pterodactyl](https://github.com/pterodactyl/wings) or the one from [Calagopus](https://github.com/calagopus/wings). Choose **Add Wings node** on the **Nodes** page, and run the commands you get on that server. Everything else stays on the other nodes.

- **Which servers:** once there's a node with Wings, new game servers from eggs always go there. Those you already have stay where they are.
- **Connections:** the panel has to reach Wings on its port (usually 8080) and on its SFTP port, and Wings has to reach the panel. Use HTTPS for both.
- **Files:** Wings has its own SFTP server, and a service's **Files** page shows how to log in. Accounts with two-factor login can't use it, because Wings can't ask for the code.
- **Not possible there yet:** moving services, S3 buckets for backups, searching in files, and a shell.

## Deploy on Dokploy

Create a **Compose** service from this repository. It runs the panel and its Postgres database.

- **Compose path:** `./docker-compose.yml`
- **Environment:** `POSTGRES_PASSWORD=` followed by a long random password
- **Domain:** service `panel`, container port `3000`, with HTTPS on

To use SFTP, also set `SFTP_PORT=` to a free port of the server, such as `2022`, and open it in the firewall. Without it, SFTP is off.

Set the password before the first deploy. Postgres keeps the first one it starts with.

### The secret key

The panel encrypts the passwords and keys it saves, such as those of services, S3 buckets and the mail server. It makes the key for that by itself and keeps it in `/data/secret.key`, in the volume `panel`. **Keep a copy of that file.** A backup of the database can't be used without it, and the panel doesn't start if it's gone. To choose the key yourself, set `VOLTADACTYL_SECRET_KEY` to at least 32 random characters before the first deploy.
