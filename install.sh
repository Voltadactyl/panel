#!/bin/sh
# Installs Voltadactyl on a Linux server, or updates it if it's already there.
#
#   curl -fsSL https://raw.githubusercontent.com/Voltadactyl/panel/main/install.sh | sudo sh
#
# It asks for a domain. To answer that in advance, such as in a script:
#
#   curl -fsSL ... | sudo VOLTADACTYL_DOMAIN=panel.example.com sh
#
# VOLTADACTYL_DOMAIN=none skips it. VOLTADACTYL_DIR chooses another folder than /opt/voltadactyl.
set -eu

DIR="${VOLTADACTYL_DIR:-/opt/voltadactyl}"

say() { printf '\n%s\n' "$*"; }
fail() {
  printf '\n%s\n' "$*" >&2
  exit 1
}

# Everything is in a function, so that nothing runs if the download is cut off.
main() {
  [ "$(uname -s)" = Linux ] || fail "This only works on Linux."
  [ "$(id -u)" = 0 ] || fail "Run this as root, such as with sudo."
  case "$(uname -m)" in
    x86_64 | amd64 | aarch64 | arm64) ;;
    *) fail "This needs a 64-bit Intel, AMD or ARM processor." ;;
  esac

  if ! command -v docker >/dev/null; then
    say "Installing Docker with the script from get.docker.com…"
    script="$(mktemp)"
    curl -fsSL https://get.docker.com -o "$script" || fail "Couldn't download Docker's script."
    sh "$script" || fail "Couldn't install Docker. Install it yourself, and run this again."
    rm -f "$script"
  fi
  docker info >/dev/null 2>&1 || fail "Docker doesn't run. Start it, and run this again."
  docker compose version >/dev/null 2>&1 ||
    fail "Docker Compose is missing. Install the package docker-compose-plugin, and run this again."

  mkdir -p "$DIR"
  cd "$DIR"
  if [ -f .env ]; then
    say "Updating the panel in $DIR…"
  else
    ask_domain
    write_env
  fi
  write_compose

  docker compose pull || fail "Couldn't download the panel."
  docker compose up -d --remove-orphans --wait --wait-timeout 240 ||
    fail "The panel didn't start. See why with: cd $DIR && docker compose logs"
  finish
}

port_is_used() {
  # The end of the local address in /proc/net/tcp, for sockets that listen.
  hex="$(printf ':%04X' "$1")"
  cat /proc/net/tcp /proc/net/tcp6 2>/dev/null |
    awk -v end="$hex" '$4 == "0A" && substr($2, length($2) - 4) == end { found = 1 } END { exit !found }'
}

ask_domain() {
  if docker network inspect dokploy-network >/dev/null 2>&1; then
    fail "This server already runs Dokploy. Add the panel there instead: https://github.com/Voltadactyl/panel/blob/main/docs/dokploy.md"
  fi
  has_proxy=yes
  if port_is_used 80 || port_is_used 443; then
    has_proxy=
    say "Something else already uses port 80 or 443, so the panel can't have its own domain and HTTPS."
    domain=none
  else
    domain="${VOLTADACTYL_DOMAIN:-}"
  fi
  # When this script comes from curl, only the terminal can still answer.
  if [ -z "$domain" ] && (: </dev/tty) 2>/dev/null; then
    say "Which domain should the panel have, such as panel.example.com? Point it to this server first."
    printf 'Leave it empty to use the IP address, without HTTPS: '
    read -r domain </dev/tty || domain=
  fi
  [ "$domain" != none ] || domain=
  case "$domain" in
    *[!A-Za-z0-9.-]* | .* | -*) fail "That isn't a domain. Leave out https:// and anything after the name." ;;
  esac
  port=3000
  while port_is_used "$port"; do port=$((port + 1)); done
}

write_env() {
  password="$(od -An -N32 -tx1 /dev/urandom | tr -d ' \n')"
  # Only root can read the password.
  (
    umask 077
    cat >.env <<EOF
# Postgres keeps the password it starts with the first time, so don't change it here.
POSTGRES_PASSWORD=$password
# The panel's domain. After a change, run: docker compose up -d
PANEL_DOMAIN=$domain
# Where the panel is without a domain. With one, only this server itself can use it.
PANEL_LISTEN=$([ -n "$domain" ] && echo 127.0.0.1 || echo 0.0.0.0):$port
# Runs Traefik, which gives the panel and your services HTTPS.
COMPOSE_PROFILES=${has_proxy:+proxy}
# Set this to a free port, such as 2022, to turn on SFTP.
SFTP_PORT=
EOF
  )
}

write_compose() {
  cat >docker-compose.yml <<'EOF'
# Made by Voltadactyl's installer, which replaces this file. Put your own changes in
# docker-compose.override.yml.
name: voltadactyl

services:
  panel:
    image: ghcr.io/voltadactyl/panel:latest
    restart: unless-stopped
    depends_on:
      voltadactyl-db:
        condition: service_healthy
    environment:
      PGHOST: voltadactyl-db
      PGUSER: voltadactyl
      PGPASSWORD: ${POSTGRES_PASSWORD:?}
      PGDATABASE: voltadactyl
      SFTP_PORT: ${SFTP_PORT:-}
      VOLTADACTYL_SFTP_ADDR: ${SFTP_PORT:+0.0.0.0:2022}
      VOLTADACTYL_CAPTCHA: ${VOLTADACTYL_CAPTCHA:-}
    volumes:
      # Holds the key that saved passwords are encrypted with.
      - panel:/data
      # Lets the panel run your services. This gives it full control over the server.
      - /var/run/docker.sock:/var/run/docker.sock
    ports:
      - "${PANEL_LISTEN:-0.0.0.0:3000}:3000"
      - "${SFTP_PORT:-0}:2022"
    labels:
      traefik.enable: "true"
      traefik.docker.network: voltadactyl_default
      traefik.http.services.voltadactyl.loadbalancer.server.port: "3000"
      traefik.http.routers.voltadactyl.rule: Host(`${PANEL_DOMAIN:-panel.invalid}`)
      traefik.http.routers.voltadactyl.entrypoints: websecure
      traefik.http.routers.voltadactyl.tls: "true"
      traefik.http.routers.voltadactyl.tls.certresolver: ${PANEL_DOMAIN:+letsencrypt}
      traefik.http.routers.voltadactyl-http.rule: Host(`${PANEL_DOMAIN:-panel.invalid}`)
      traefik.http.routers.voltadactyl-http.entrypoints: web
      traefik.http.routers.voltadactyl-http.middlewares: voltadactyl-https
      traefik.http.middlewares.voltadactyl-https.redirectscheme.scheme: https

  voltadactyl-db:
    image: postgres:17-alpine
    restart: unless-stopped
    environment:
      POSTGRES_USER: voltadactyl
      POSTGRES_PASSWORD: ${POSTGRES_PASSWORD:?}
      POSTGRES_DB: voltadactyl
    volumes:
      - postgres:/var/lib/postgresql/data
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -h 127.0.0.1 -U voltadactyl"]
      interval: 5s
      timeout: 5s
      retries: 12

  # Gives domains HTTPS, in the same way as Dokploy's proxy. That's why the network has its name.
  proxy:
    image: traefik:v3.6
    profiles: [proxy]
    restart: unless-stopped
    command:
      - --providers.docker.exposedbydefault=false
      - --entrypoints.web.address=:80
      - --entrypoints.websecure.address=:443
      - --certificatesresolvers.letsencrypt.acme.storage=/certificates/acme.json
      - --certificatesresolvers.letsencrypt.acme.httpchallenge.entrypoint=web
    ports:
      - "80:80"
      - "443:443"
    volumes:
      - certificates:/certificates
      - /var/run/docker.sock:/var/run/docker.sock:ro
    networks: [default, domains]

networks:
  domains:
    name: dokploy-network

volumes:
  panel:
  postgres:
  certificates:
EOF
}

setting() { sed -n "s/^$1=//p" .env; }

finish() {
  domain="$(setting PANEL_DOMAIN)"
  if [ -n "$domain" ]; then
    url="https://$domain"
  else
    listen="$(setting PANEL_LISTEN)"
    address="$(hostname -I 2>/dev/null | cut -d' ' -f1)"
    url="http://${address:-localhost}:${listen##*:}"
  fi
  say "Voltadactyl runs at $url"
  echo "Open it now if this is a new panel, because the first account becomes the admin."
  if [ -z "$domain" ]; then
    echo "Without HTTPS, others on the network can read what you send, such as your password."
  fi
  echo "Its files and settings are in $DIR. Keep a copy of the key in /data/secret.key too:"
  echo "  cd $DIR && docker compose cp panel:/data/secret.key ."
}

main "$@"
