# Services

Only admins can add services, under **Admin**, **Services**: PostgreSQL, MySQL, MariaDB, MongoDB, Redis, Valkey, Adminer, Uptime Kuma, n8n or any Docker image. Open a service to use its console, see its connection details, or stop it.

- **Game servers:** Minecraft, Terraria and Factorio need a public port, which you add on the node's page first.
- **Eggs:** the panel comes with eggs for Minecraft and other games, in groups. Under **Admin**, **Eggs** you can import more from Pterodactyl or Pelican, with a link or a file. They all show up under **Add game server**. Eggs you remove don't come back. Open an egg to see who made it, its variables and its install script, to export it, or to update it. Servers you already have keep the version they were made with. An egg runs its own script and Docker image, so only import ones you trust. They can also run on [Wings](nodes.md). The panel can't change XML config files for you yet.
- **Minecraft networks:** add Velocity, BungeeCord or Waterfall and enter the names of the servers behind it. On those servers, choose to let players join through a proxy. They then trust the proxy and have no public port.
- **From GitHub:** the panel builds a repository and deploys new commits within about a minute of a push. Without a Dockerfile, it finds out by itself how to run Node.js, Python, PHP, Ruby, Go, Rust and plain websites. If a build fails, the version from before keeps running. Private repositories need an access token.
- **Go back:** the service's page lists its last versions, and can run an earlier one again without building it. That only changes the code, not the data.
- **Docker Compose:** run an app made of several containers as one service. Paste the file, and choose which container gets the domain and public port. Folders such as `./data` become volumes. It can't use other files next to the Compose file or build images.
- **Private images:** log in to Docker Hub, GitHub or your own registry under **Admin**, **Registries**.
- **Console:** shows a service's output live, and can switch to a shell inside its container. Game servers also have a box to send commands.
- **Files:** browse, edit, upload and download a service's files, also while it's stopped. You can also zip and unpack them, search names and text, and download a file straight from a link. For large uploads, turn on SFTP with `SFTP_PORT` and use the address on the service's **Files** page with your panel password. With two-factor login on, set your program to ask for the password (in FileZilla, the logon type **Interactive**), so that it can ask for a code too. The first time, the panel builds a small helper image for this on the node.
- **Software:** change a Minecraft server's type and version, and install plugins, mods and modpacks from Modrinth, Hangar and SpigotMC. Modpacks come from Modrinth and change the server's type and version, so back up first.
- **Minecraft settings:** change what's in `server.properties` with normal fields and switches, on the service's **Settings** page.
- **Players:** see who's on a Minecraft: Java Edition server, and kick, ban, op or whitelist them with buttons.
- **Backups:** make, download and restore copies of a service's data. A Minecraft server keeps running while one is made, and other services freeze for a moment. You can make 10 per service, and the panel keeps the newest 7 that a schedule made. They stay on the server, unless you add an S3 bucket under **Admin**, **Storage** and choose it on the node's page.
- **Users:** give accounts that aren't admins access to a service, and choose what they can do with it. They don't see other services.
- **Limits:** each service can have a memory, CPU and disk limit. The panel measures disk space every minute and stops a service that uses more, so it can go over for a moment. Builds don't count towards the limits.
- **Between services:** services on the same node share a private network and connect using each other's names.
- **Usage:** every service has graphs of its processor, memory and network use, for up to 30 days. Minecraft servers and proxies also show how many people play. The panel measures once a minute.
- **Domains:** apps and your own images can have a domain with HTTPS. This uses the proxy that comes with Dokploy or with the panel's installer. Point the domain to the server with an A record first.
- **Game server names:** add a domain that uses Cloudflare under **Admin**, **Domains**, and every new game server gets a name on it, such as `smp.example.com`. The panel makes the DNS records and keeps them up to date. A server can also use someone's own domain, such as `play.example.net`: set it on its **Network** page, which then shows which DNS records to add. Only Minecraft: Java Edition finds the port by itself. For other games, players also enter the port.
- **Public ports:** any service can also have a port that's open to the whole internet, without HTTPS. Without a domain or a public port, a service is private.
- **Databases:** a service can get its own databases, with their own user, on a PostgreSQL, MySQL or MariaDB service of the same node. Add them on its **Databases** page.
- **Schedules:** the panel can start, stop, restart or back up a service, or send a game server a command, every hour, day or week or at other times with cron. A schedule can have several steps with waits in between: warn players, wait 5 minutes, back up, then restart. A time is skipped if the schedule is still busy with the last one.
- **Suspend and reinstall:** a suspended service can't run, but keeps its data. Reinstalling deletes its data and keeps its settings, passwords and backups.
- **Data:** removing a service permanently deletes its data and its backups.

The panel controls Docker through `/var/run/docker.sock`, so **an admin account has full control over the server**. Only make people you trust with that admins.
