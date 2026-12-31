# Dokploy

Create a **Compose** service from this repository. It runs the panel and its Postgres database.

- **Compose path:** `./docker-compose.yml`
- **Environment:** `POSTGRES_PASSWORD=` followed by a long random password
- **Domain:** service `panel`, container port `3000`, with HTTPS on

To use SFTP, also set `SFTP_PORT=` to a free port of the server, such as `2022`, and open it in the firewall. Without it, SFTP is off.

Set the password before the first deploy. Postgres keeps the first one it starts with.

## Updates

Dokploy builds the panel from this repository, so **Deploy** there gives you the newest code. The panel can also update itself under **Admin**, **Updates**. That lasts until Dokploy deploys it again.
