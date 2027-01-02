FROM rust:1-slim-trixie AS backend
WORKDIR /src
COPY backend/ ./
RUN cargo build --locked --release

FROM node:22-trixie-slim AS frontend
WORKDIR /src
RUN corepack enable
COPY frontend/package.json frontend/pnpm-lock.yaml frontend/pnpm-workspace.yaml ./
RUN pnpm install --frozen-lockfile
COPY frontend/ ./
RUN NEXT_OUTPUT=standalone pnpm build

FROM node:22-trixie-slim
WORKDIR /app
ENV NODE_ENV=production VOLTADACTYL_SFTP_ADDR=0.0.0.0:2022 VOLTADACTYL_KEY_FILE=/data/secret.key
# The backend reaches other servers over SSH and gets code from GitHub.
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates git openssh-client && rm -rf /var/lib/apt/lists/*
COPY --from=backend /src/target/release/voltadactyl /usr/local/bin/
COPY backend/eggs/LICENSE ./licenses/eggs
COPY --from=frontend /src/.next/standalone ./
COPY --from=frontend /src/.next/static ./.next/static
# Only the backend can read the key in there.
RUN chown node:node /app/.next && mkdir -m 700 /data
EXPOSE 3000 2022
HEALTHCHECK --interval=10s --timeout=5s --start-period=10s CMD ["node", "-e", "Promise.all(['http://127.0.0.1:3000/', 'http://127.0.0.1:4000/api/health'].map((url) => fetch(url))).then((all) => process.exit(all.every((r) => r.ok) ? 0 : 1), () => process.exit(1))"]
# Runs the backend and frontend together, and stops the container if either exits.
# Only the backend is root, which it needs to use Docker. The frontend faces the internet.
SHELL ["bash", "-c"]
CMD stop() { kill -INT $(jobs -p) 2>/dev/null; wait; }; \
  trap "stop; exit 0" TERM INT; \
  voltadactyl & \
  HOSTNAME=0.0.0.0 PORT=3000 HOME=/tmp \
    setpriv --reuid=node --regid=node --init-groups --no-new-privs node server.js & \
  wait -n; stop; exit 1
